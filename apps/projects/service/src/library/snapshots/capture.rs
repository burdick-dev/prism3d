use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, InsertStatement, JoinType, Order, PostgresQueryBuilder,
    Query, Returning, UnionType, WithClause,
};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{
    ApiError, Library, Profile, ProjectPath, SNAPSHOTS, Summary, conflict, label, store, summary,
};

const FILES: &str = "project_files";
const REVISIONS: &str = "project_file_revisions";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Capture {
    request_id: Uuid,
    generation: i64,
    name: String,
    description: Option<String>,
    #[serde(default)]
    release: bool,
}

impl Capture {
    fn validate(mut self) -> Result<Self, ApiError> {
        self.name = label(
            &self.name,
            100,
            "Use a snapshot name of 1 to 100 characters.",
        )?;
        self.description = self
            .description
            .as_deref()
            .map(str::trim)
            .filter(|notes| !notes.is_empty())
            .map(str::to_owned);
        if let Some(notes) = &self.description
            && (notes.chars().count() > 2000 || notes.contains('\0'))
        {
            return Err(ApiError::invalid(
                "Use up to 2000 characters for snapshot notes.",
            ));
        }
        Ok(self)
    }

    // Test the receipt before the generation: a successful capture can have
    // been followed by another save or release before the client reconnects.
    async fn replay(
        &self,
        tx: &mut PgTransaction<'_>,
        project: Uuid,
        profile: Uuid,
    ) -> Result<Option<Uuid>, ApiError> {
        let same_description = Expr::cust_with_exprs(
            "($1 IS NOT DISTINCT FROM $2)",
            [
                Expr::col("description"),
                Expr::val(self.description.as_deref()),
            ],
        );
        let (sql, args) = Query::select()
            .column("id")
            .expr(
                Expr::col("generation")
                    .eq(self.generation)
                    .and(Expr::col("name").eq(self.name.as_str()))
                    .and(same_description)
                    .and(Expr::col("created_as_release").eq(self.release)),
            )
            .from(SNAPSHOTS)
            .and_where(Expr::col("project_id").eq(project))
            .and_where(Expr::col("created_by").eq(profile))
            .and_where(Expr::col("request_id").eq(self.request_id))
            .build_sqlx(PostgresQueryBuilder);
        let receipt: Option<(Uuid, bool)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await?;
        match receipt {
            Some((_, false)) => Err(conflict("This request already created another snapshot.")),
            _ => Ok(receipt.map(|(id, _)| id)),
        }
    }

    async fn insert(
        &self,
        tx: &mut PgTransaction<'_>,
        project: Uuid,
        profile: Uuid,
    ) -> Result<Uuid, ApiError> {
        let shown = store::get(&mut **tx, profile, project)
            .await?
            .ok_or_else(ApiError::not_found)?
            .with_presentation();
        let source = Query::select()
            .exprs([
                Expr::col("id"),
                Expr::val(profile),
                Expr::val(self.request_id),
                Expr::col("working_generation"),
                Expr::val(self.name.as_str()),
                Expr::val(self.description.as_deref()),
                Expr::val(self.release),
                Expr::val(self.release.then_some(profile)),
                Expr::val(shown.title),
                Expr::val(shown.source_url),
                Expr::val(shown.creator),
                Expr::val(shown.license),
            ])
            .from("projects")
            .and_where(Expr::col("id").eq(project))
            .and_where(Expr::col("working_generation").eq(self.generation))
            .take();
        let (sql, args) = Query::insert()
            .into_table(SNAPSHOTS)
            .columns([
                "project_id",
                "created_by",
                "request_id",
                "generation",
                "name",
                "description",
                "created_as_release",
                "released_by",
                "title",
                "source_url",
                "creator",
                "license",
            ])
            .select_from(source)
            .expect("the matching project supplies all snapshot fields")
            .returning(Returning::new().column("id"))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await
            .map_err(capture_error)?
            .ok_or_else(|| {
                conflict("The project changed. Refresh and review the saved files first.")
            })
    }
}

fn capture_error(error: sqlx::Error) -> ApiError {
    if error.as_database_error().and_then(|e| e.constraint()) == Some("project_snapshot_name") {
        conflict("A snapshot with that name already exists in this project.")
    } else {
        error.into()
    }
}

pub(super) async fn create(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    body: Result<Json<Capture>, JsonRejection>,
) -> Result<(StatusCode, Json<Summary>), ApiError> {
    let Path(project) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(request) =
        body.map_err(|_rejection| ApiError::invalid("Provide valid snapshot details."))?;
    let request = request.validate()?;
    if let Some(id) = request.replay(&mut tx, project, profile.0).await? {
        return Ok((StatusCode::OK, Json(summary(&mut tx, project, id).await?)));
    }
    let id = request.insert(&mut tx, project, profile.0).await?;
    select_files(&mut tx, project, id).await?;
    let result = summary(&mut tx, project, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(result)))
}

async fn select_files(tx: &mut PgTransaction<'_>, project: Uuid, id: Uuid) -> Result<(), ApiError> {
    let models = Query::select()
        .expr(id)
        .columns(["project_id", "id", "name"])
        .from("project_models")
        .and_where(Expr::col("project_id").eq(project))
        .take();
    let (sql, args) = Query::insert()
        .into_table("project_snapshot_models")
        .columns(["snapshot_id", "project_id", "model_id", "name"])
        .select_from(models)
        .expect("the source supplies all snapshot model fields")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    let (sql, args) = capture_entries(project, id).build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn capture_entries(project: Uuid, snapshot: Uuid) -> InsertStatement {
    let entries = Query::select()
        .expr(snapshot)
        .columns([
            ("f", "project_id"),
            ("f", "id"),
            ("f", "model_id"),
            ("r", "id"),
        ])
        .expr(Expr::col(("selected", "id")).is_not_null())
        .column(("d", "revision_id"))
        .from("required")
        .join_as(
            JoinType::InnerJoin,
            REVISIONS,
            "r",
            Expr::col(("r", "id")).equals(("required", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            FILES,
            "f",
            Expr::col(("f", "id")).equals(("r", "file_id")),
        )
        .left_join(
            "selected",
            Expr::col(("selected", "id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_derivations",
            "d",
            Expr::col(("d", "revision_id")).equals(("r", "id")),
        )
        .take();
    Query::insert()
        .with_cte(snapshot_revisions(project))
        .into_table("project_snapshot_entries")
        .columns([
            "snapshot_id",
            "project_id",
            "file_id",
            "model_id",
            "revision_id",
            "selected",
            "derivation_id",
        ])
        .select_from(entries)
        .expect("the revision closure supplies all snapshot entry fields")
        .take()
}

fn snapshot_revisions(project: Uuid) -> WithClause {
    // Like the working manifest, select by save order, not by branch or clock.
    let latest = Query::select()
        .column("id")
        .from(REVISIONS)
        .and_where(Expr::col("file_id").equals(("f", "id")))
        .order_by("revision_number", Order::Desc)
        .limit(1)
        .take();
    let selected = Query::select()
        .column(("latest", "id"))
        .from_as(FILES, "f")
        .join_lateral(JoinType::InnerJoin, latest, "latest", Expr::val(true))
        .and_where(Expr::col(("f", "project_id")).eq(project))
        .take();

    let inputs = Query::select()
        .columns(["revision_id", "input_revision_id"])
        .from("project_revision_inputs")
        .and_where(Expr::col("project_id").eq(project))
        .take();
    let edges = Query::select()
        .columns(["id", "parent_revision_id"])
        .from(REVISIONS)
        .and_where(Expr::col("parent_revision_id").is_not_null())
        .union(UnionType::All, inputs)
        .take();
    let sources = Query::select()
        .column(("edges", "source"))
        .from("required")
        .inner_join(
            "edges",
            Expr::col(("edges", "child")).equals(("required", "id")),
        )
        .take();
    // Follow both kinds of edges, visiting shared inputs just once. Keep the
    // Library import receipt even for a legacy project with disconnected roots.
    let required = Query::select()
        .column("id")
        .from("selected")
        .union(UnionType::Distinct, library_import(project))
        .union(UnionType::Distinct, sources)
        .take();
    WithClause::new()
        .recursive(true)
        .cte(
            CommonTableExpression::new()
                .table_name("selected")
                .query(selected)
                .to_owned(),
        )
        .cte(
            CommonTableExpression::new()
                .table_name("edges")
                .columns(["child", "source"])
                .materialized(false)
                .query(edges)
                .to_owned(),
        )
        .cte(
            CommonTableExpression::new()
                .table_name("required")
                .column("id")
                .query(required)
                .to_owned(),
        )
        .to_owned()
}

fn library_import(project: Uuid) -> sea_query::SelectStatement {
    Query::select()
        .column(("i", "revision_id"))
        .from_as("project_imports", "i")
        .join_as(
            JoinType::InnerJoin,
            REVISIONS,
            "r",
            Expr::col(("r", "id")).equals(("i", "revision_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            FILES,
            "f",
            Expr::col(("f", "id")).equals(("r", "file_id")),
        )
        .and_where(Expr::col(("f", "project_id")).eq(project))
        .take()
}
