use sea_query::extension::postgres::PgExpr;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, Returning,
    SelectStatement, UnionType, WithClause,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgTransaction, types::Json};
use uuid::Uuid;

use super::super::SavedEntry;
use super::{ApiError, Destination, Receipt, Request, StagedFile, store};

const REVISIONS: &str = "project_file_revisions";
const REVISION_CREDITS: &str = "project_revision_credits";
const CREDITS: &str = "credits";
const SOURCE_CREDITS: &str = "source_credits";
const CREDIT_LIMIT: i64 = 1_048_576;

#[derive(sqlx::FromRow)]
pub(super) struct Credit {
    supplied: Value,
    embedded: Value,
    sources: Option<Value>,
}

impl Request {
    pub(super) async fn credit(&self, tx: &mut PgTransaction<'_>) -> Result<Credit, ApiError> {
        let (sql, args) =
            credit_query(self.selection.source.revision_id).build_sqlx(PostgresQueryBuilder);
        let credit: Credit = sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_one(&mut **tx)
            .await?;
        if credit.sources.is_none() {
            return Err(ApiError::size_limit());
        }
        Ok(credit)
    }

    async fn destination(&self, tx: &mut PgTransaction<'_>) -> Result<(Uuid, &str), ApiError> {
        Ok(match &self.selection.destination {
            Destination::New { title } => {
                let (id, _) =
                    store::create_private(tx, self.profile, title, self.selection.location_id)
                        .await?;
                (id, "Model 1")
            }
            Destination::NewModel {
                project_id, name, ..
            } => (*project_id, name.as_str()),
        })
    }

    pub(super) async fn publish(
        self,
        tx: &mut PgTransaction<'_>,
        file: &StagedFile,
    ) -> Result<Receipt, ApiError> {
        let credit = self.credit(tx).await?;
        let (project_id, name) = self.destination(tx).await?;
        let (model, file_id) =
            store::initial_file(tx, project_id, name, &file.original.file_name).await?;
        let entry = SavedEntry {
            id: self.selection.import_id,
            file_id,
            revision_id: Uuid::new_v4(),
            model_id: Some(model),
            member: None,
            bundle_sha256: None,
        };
        self.copy_revision(tx, &entry, file, &credit.supplied)
            .await?;
        let revision = entry.revision_id;
        credit.record(tx, revision).await?;
        if matches!(self.selection.destination, Destination::New { .. }) {
            store::anchor(
                tx,
                self.profile,
                self.selection.import_id,
                revision,
                Some(&self.intent),
                file.embedded.as_ref().map(|info| (info, None)),
            )
            .await?;
        }
        let receipt = Receipt {
            project_id,
            entries: Json(vec![entry]),
        };
        receipt
            .record(tx, self.profile, self.selection.import_id, &self.intent)
            .await?;
        Ok(receipt)
    }

    async fn copy_revision(
        &self,
        tx: &mut PgTransaction<'_>,
        entry: &SavedEntry,
        file: &StagedFile,
        supplied: &Value,
    ) -> Result<(), ApiError> {
        let original = serde_json::to_value(&file.original)
            .map_err(ApiError::internal_cause("encode copied original"))?;
        let claims = Expr::val(supplied.clone());
        let source = Query::select()
            .exprs([
                Expr::val(entry.revision_id),
                Expr::val(entry.file_id),
                Expr::val(self.profile),
                Expr::val("revision"),
            ])
            .columns(["id", "original", "manifest", "manifest_sha256"])
            .exprs(
                ["source_url", "creator", "license"].map(|key| claims.clone().cast_json_field(key)),
            )
            .from(REVISIONS)
            .and_where(Expr::col("id").eq(self.selection.source.revision_id))
            .and_where(Expr::col("original").eq(original))
            .take();
        let (sql, args) = Query::insert()
            .into_table(REVISIONS)
            .columns([
                "id",
                "file_id",
                "saved_by",
                "origin",
                "source_revision_id",
                "original",
                "manifest",
                "manifest_sha256",
                "source_url",
                "creator",
                "license",
            ])
            .select_from(source)
            .expect("the source supplies all copied revision fields")
            .returning(Returning::new().column("id"))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(super::conflict)?;
        Ok(())
    }
}

impl Credit {
    async fn record(self, tx: &mut PgTransaction<'_>, revision: Uuid) -> Result<(), ApiError> {
        let attribution = Func::cust("jsonb_build_object").args([
            Expr::val("method"),
            Expr::val("revision"),
            Expr::val("acquired_at"),
            Expr::col("saved_at"),
            Expr::val("user"),
            Expr::val(self.supplied),
            Expr::val("embedded"),
            Expr::val(self.embedded),
            Expr::val(SOURCE_CREDITS),
            Expr::val(self.sources),
        ]);
        let source = Query::select()
            .column("id")
            .expr(attribution)
            .from(REVISIONS)
            .and_where(Expr::col("id").eq(revision))
            .take();
        let (sql, args) = Query::insert()
            .into_table(REVISION_CREDITS)
            .columns(["revision_id", "attribution"])
            .select_from(source)
            .expect("the saved revision supplies its ID and attribution")
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }
}

// Freeze only public claims. The source pointer stays on the revision, not
// in the JSON also used in working folders and downloadable archives.
fn credit_query(revision: Uuid) -> SelectStatement {
    let ancestors = Query::select()
        .column(("e", "source"))
        .from("required")
        .join_as(
            JoinType::InnerJoin,
            "project_revision_edges",
            "e",
            Expr::col(("e", "child")).equals(("required", "id")),
        )
        .take();
    let required = Query::select()
        .expr(Expr::val(revision).cast_as("uuid"))
        .union(UnionType::Distinct, ancestors)
        .take();
    let credits = Query::select()
        .columns([("c", "revision_id"), ("c", "attribution")])
        .from("required")
        .join_as(
            JoinType::InnerJoin,
            REVISION_CREDITS,
            "c",
            Expr::col(("c", "revision_id")).equals(("required", "id")),
        )
        .take();
    let closure = WithClause::new()
        .recursive(true)
        .cte(
            CommonTableExpression::new()
                .table_name("required")
                .column("id")
                .query(required)
                .to_owned(),
        )
        .cte(
            CommonTableExpression::new()
                .table_name(CREDITS)
                .query(credits)
                .to_owned(),
        )
        .cte(
            CommonTableExpression::new()
                .table_name("records")
                .query(credit_records())
                .to_owned(),
        )
        .to_owned();
    let field = |key| {
        Query::select()
            .expr(Expr::col("attribution").get_json_field(key))
            .from(CREDITS)
            .and_where(Expr::col("revision_id").eq(revision))
            .take()
    };
    let credit_bytes = Func::cust("octet_length").arg(Expr::col("credit").cast_as("text"));
    let sorted_sources = Expr::cust("jsonb_agg(credit ORDER BY credit)");
    Query::select()
        .with_cte(closure)
        .expr_as(field("user"), "supplied")
        .expr_as(field("embedded"), "embedded")
        .expr_as(
            Expr::case(credit_bytes.sum().lte(CREDIT_LIMIT), sorted_sources),
            "sources",
        )
        .from("records")
        .take()
}

fn credit_records() -> SelectStatement {
    // A chain of copies must stay flat. Do not duplicate shared inputs.
    let inherited = Query::select()
        .expr(
            Func::cust("jsonb_array_elements")
                .arg(Expr::col("attribution").get_json_field(SOURCE_CREDITS)),
        )
        .from(CREDITS)
        .take();
    Query::select()
        .expr_as(Expr::col("attribution").sub(SOURCE_CREDITS), "credit")
        .from(CREDITS)
        .union(UnionType::Distinct, inherited)
        .take()
}
