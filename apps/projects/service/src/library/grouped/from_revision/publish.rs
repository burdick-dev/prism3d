use sea_query::{
    BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, Returning,
    SelectStatement, UnionType, WithClause,
};
use serde_json::Value;
use sqlx::types::Json;
use uuid::Uuid;

use super::super::SavedEntry;
use super::{ApiError, Destination, Receipt, Request, StagedFile, store};
use crate::database::{Engine, Transaction, expressions, query_tx};

mod sqlite_credit;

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
    pub(super) async fn credit(&self, tx: &mut Transaction<'_>) -> Result<Credit, ApiError> {
        let engine = tx.engine();
        let query = credit_query(engine, self.selection.source.revision_id);
        let mut credit: Credit = query_tx!(tx, query, query_as_with, fetch_one)?;
        let sources = credit.sources.as_mut().ok_or_else(ApiError::size_limit)?;
        if engine == Engine::Sqlite {
            sqlite_credit::finish(sources, CREDIT_LIMIT)?;
        }
        Ok(credit)
    }

    async fn destination(&self, tx: &mut Transaction<'_>) -> Result<(Uuid, &str), ApiError> {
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
        tx: &mut Transaction<'_>,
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
        tx: &mut Transaction<'_>,
        entry: &SavedEntry,
        file: &StagedFile,
        supplied: &Value,
    ) -> Result<(), ApiError> {
        let original = serde_json::to_value(&file.original)
            .map_err(ApiError::internal_cause("encode copied original"))?;
        let engine = tx.engine();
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
                ["source_url", "creator", "license"]
                    .map(|key| expressions::json_text(engine, claims.clone(), key)),
            )
            .from(REVISIONS)
            .and_where(Expr::col("id").eq(self.selection.source.revision_id))
            .and_where(expressions::same_json(
                engine,
                Expr::col("original"),
                Expr::val(original),
            ))
            .take();
        let query = Query::insert()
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
            .take();
        query_tx!(tx, query, query_with, fetch_optional)?.ok_or_else(super::conflict)?;
        Ok(())
    }
}

impl Credit {
    async fn record(self, tx: &mut Transaction<'_>, revision: Uuid) -> Result<(), ApiError> {
        let engine = tx.engine();
        let object = match engine {
            Engine::Postgres => "jsonb_build_object",
            Engine::Sqlite => "json_object",
        };
        let document = |expr| match engine {
            Engine::Postgres => expr,
            Engine::Sqlite => Func::cust("json").arg(expr).into(),
        };
        let attribution = Func::cust(object).args([
            Expr::val("method"),
            Expr::val("revision"),
            Expr::val("acquired_at"),
            expressions::json_timestamp(engine, Expr::col("saved_at")),
            Expr::val("user"),
            document(Expr::val(self.supplied)),
            Expr::val("embedded"),
            document(Expr::val(self.embedded)),
            Expr::val(SOURCE_CREDITS),
            document(Expr::val(self.sources)),
        ]);
        let source = Query::select()
            .column("id")
            .expr(attribution)
            .from(REVISIONS)
            .and_where(Expr::col("id").eq(revision))
            .take();
        let query = Query::insert()
            .into_table(REVISION_CREDITS)
            .columns(["revision_id", "attribution"])
            .select_from(source)
            .expect("the saved revision supplies its ID and attribution")
            .take();
        query_tx!(tx, query, query_with, execute)?;
        Ok(())
    }
}

// Freeze only public claims. The source pointer stays on the revision, not
// in the JSON also used in working folders and downloadable archives.
fn credit_query(engine: Engine, revision: Uuid) -> SelectStatement {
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
    let start = match engine {
        Engine::Postgres => Expr::val(revision).cast_as("uuid"),
        Engine::Sqlite => Expr::val(revision),
    };
    let required = Query::select()
        .expr(start)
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
                .query(credit_records(engine))
                .to_owned(),
        )
        .to_owned();
    let field = |key| {
        Query::select()
            .expr(document_field(key))
            .from(CREDITS)
            .and_where(Expr::col("revision_id").eq(revision))
            .take()
    };
    let (credit_bytes, sources) = match engine {
        Engine::Postgres => (
            Expr::cust("octet_length(credit::text)"),
            Expr::cust("jsonb_agg(credit ORDER BY credit)"),
        ),
        Engine::Sqlite => (
            Expr::cust("length(cast(credit as blob))"),
            Expr::cust("json_group_array(json(credit))"),
        ),
    };
    Query::select()
        .with_cte(closure)
        .expr_as(field("user"), "supplied")
        .expr_as(field("embedded"), "embedded")
        .expr_as(
            Expr::case(credit_bytes.sum().lte(CREDIT_LIMIT), sources),
            "sources",
        )
        .from("records")
        .take()
}

fn document_field(key: &'static str) -> Expr {
    Expr::col("attribution").binary(BinOper::Custom("->"), key)
}

fn credit_records(engine: Engine) -> SelectStatement {
    // A chain of copies must stay flat. Do not duplicate shared inputs.
    let mut inherited = Query::select();
    inherited.from(CREDITS);
    let base = match engine {
        Engine::Postgres => {
            inherited.expr(Func::cust("jsonb_array_elements").arg(document_field(SOURCE_CREDITS)));
            Expr::col("attribution").sub(SOURCE_CREDITS)
        }
        Engine::Sqlite => {
            inherited
                .expr(Func::cust("json").arg(Expr::col(("source", "value"))))
                .from_function(
                    Func::cust("json_each").arg(document_field(SOURCE_CREDITS)),
                    "source",
                );
            Func::cust("json_remove")
                .args([Expr::col("attribution"), Expr::val("$.source_credits")])
                .into()
        }
    };
    Query::select()
        .expr_as(base, "credit")
        .from(CREDITS)
        .union(UnionType::Distinct, inherited)
        .take()
}
