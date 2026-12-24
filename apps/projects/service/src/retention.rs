//! Storage holds for the trusted production workflow. Not a browser API.
//! Give each independent obligation its own ID. Acquire the next hold before
//! releasing the previous one; a crash must err on the side of retaining bytes.

use sea_query::extension::postgres::PgExpr;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Query, SelectStatement, Value,
};
use uuid::Uuid;

use crate::database::expressions::{self, clock};
use crate::database::{Engine, Pool, Transaction, query_tx};

const REFERENCES: &str = "project_production_references";
const ARTIFACTS: &str = "project_artifacts";

#[derive(Clone, Copy, Debug)]
pub enum Target {
    Revision {
        project: Uuid,
        revision: Uuid,
    },
    Artifact(Uuid),
    /// A numbered toolpath on this exact inspected Library attachment.
    RevisionPlate {
        project: Uuid,
        revision: Uuid,
        number: u32,
    },
    /// A numbered toolpath in the submitter's inspected standalone package.
    ArtifactPlate {
        artifact: Uuid,
        number: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Reference {
    pub id: Uuid,
    pub profile: Uuid,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "project_hold_state", rename_all = "lowercase")]
pub enum State {
    Pending,
    Live,
    Uncertain,
    Released,
    Printed,
}

#[derive(Clone, Copy, Debug)]
pub enum Change {
    Start,
    Uncertain,
    Cancel,
    /// Only after the workflow has resolved the physical outcome and no
    /// print record needs this hold. A disconnect or timeout is not enough.
    Reconciled,
    PrintRecorded,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("reference or original unavailable")]
    Unavailable,
    #[error("reference already used or transition conflicts with its state")]
    Conflict,
    #[error("production reference storage failed")]
    Database(#[from] sqlx::Error),
}

impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Live => "live",
            Self::Uncertain => "uncertain",
            Self::Released => "released",
            Self::Printed => "printed",
        }
    }

    fn after(self, change: Change) -> Result<Self, Error> {
        // A recorded print is permanent. A delayed confirmation must also
        // win a race with release, never the other way around.
        match (self, change) {
            (_, Change::PrintRecorded) | (Self::Printed, _) => Ok(Self::Printed),
            (Self::Pending | Self::Live, Change::Start) => Ok(Self::Live),
            (Self::Live | Self::Uncertain, Change::Uncertain) => Ok(Self::Uncertain),
            (Self::Pending | Self::Released, Change::Cancel)
            | (Self::Live | Self::Uncertain | Self::Released, Change::Reconciled) => {
                Ok(Self::Released)
            }
            _ => Err(Error::Conflict),
        }
    }
}

impl Target {
    fn ids(self) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Revision { project, revision }
            | Self::RevisionPlate {
                project, revision, ..
            } => (Some(project), Some(revision), None),
            Self::Artifact(id) | Self::ArtifactPlate { artifact: id, .. } => (None, None, Some(id)),
        }
    }

    fn plate_number(self) -> Option<i64> {
        match self {
            Self::RevisionPlate { number, .. } | Self::ArtifactPlate { number, .. } => {
                Some(number.into())
            }
            Self::Revision { .. } | Self::Artifact(_) => None,
        }
    }

    async fn authorize(self, tx: &mut Transaction<'_>, profile: Uuid) -> Result<(), Error> {
        let engine = tx.engine();
        let number = self.plate_number();
        let statement = match self {
            Self::Revision { project, revision }
            | Self::RevisionPlate {
                project, revision, ..
            } => authorize_revision(engine, profile, project, revision, number),
            Self::Artifact(id) | Self::ArtifactPlate { artifact: id, .. } => {
                let mut query = Query::select();
                query
                    .column(("a", "id"))
                    .from_as(ARTIFACTS, "a")
                    .and_where(Expr::col(("a", "id")).eq(id))
                    .and_where(Expr::col(("a", "profile_id")).eq(profile))
                    .lock(LockType::Share);
                if let Some(number) = number {
                    query.and_where(matching_plate(engine, number));
                }
                query
            }
        };
        query_tx!(tx, statement, query_with, fetch_optional)?.ok_or(Error::Unavailable)?;
        // Read after taking the lock, so a discard this waited for counts.
        // An upload already held by a print is always usable.
        let (_, _, Some(artifact)) = self.ids() else {
            return Ok(());
        };
        let statement = Query::select()
            .expr(Expr::val(1_i32))
            .from("project_artifact_retention")
            .and_where(Expr::col("artifact_id").eq(artifact))
            .and_where(Expr::col("state").is_in(["kept", "unused"]))
            .take();
        query_tx!(tx, statement, query_with, fetch_optional)?.ok_or(Error::Unavailable)?;
        Ok(())
    }
}

fn authorize_revision(
    engine: Engine,
    profile: Uuid,
    project: Uuid,
    revision: Uuid,
    number: Option<i64>,
) -> SelectStatement {
    let mut statement = Query::select();
    statement
        .column(("r", "id"))
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "m",
            Expr::col(("m", "project_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "project_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(project))
        .and_where(Expr::col(("r", "id")).eq(revision))
        .and_where(Expr::col(("m", "profile_id")).eq(profile))
        .and_where(Expr::col(("m", "access")).eq("write"))
        .and_where(Expr::col(("r", "original")).is_not_null())
        .lock_with_tables(LockType::Share, ["p", "m"]);
    if let Some(number) = number {
        let source = Query::select()
            .expr(Expr::val(1_i32))
            .from_as(ARTIFACTS, "a")
            .and_where(Expr::col(("a", "id")).equals(("r", "source_artifact_id")))
            .and_where(same_original(engine))
            .and_where(matching_plate(engine, number))
            .take();
        statement.and_where(Expr::exists(source));
    }
    statement
}

fn same_original(engine: Engine) -> Expr {
    expressions::same_json(
        engine,
        Expr::col(("a", "original")),
        Expr::col(("r", "original")),
    )
}

fn matching_plate(engine: Engine, number: i64) -> Expr {
    let plates = Expr::col(("a", "plates"));
    let present = match engine {
        Engine::Postgres => {
            let plate =
                Func::cust("jsonb_build_object").args([Expr::val("number"), Expr::val(number)]);
            plates.contains(Func::cust("jsonb_build_array").arg(plate))
        }
        Engine::Sqlite => sqlite_matching_plate(plates, number),
    };
    Expr::col(("a", "kind")).eq("sliced_3mf").and(present)
}

fn sqlite_matching_plate(plates: Expr, number: i64) -> Expr {
    // JSONB containment requires a numeric member of an object, not a text
    // label or a boolean. Only pass objects, not unquoted scalars, to JSON1.
    let object: Expr = Expr::case(
        Expr::col(("plate", "type")).eq("object"),
        Expr::col(("plate", "value")),
    )
    .into();
    let matching = Query::select()
        .expr(Expr::val(1_i32))
        .from_function(Func::cust("json_each").arg(plates), "plate")
        .and_where(
            Expr::from(Func::cust("json_type").arg(object.clone()).arg("$.number"))
                .is_in(["integer", "real"]),
        )
        .and_where(Expr::from(Func::cust("json_extract").arg(object).arg("$.number")).eq(number))
        .take();
    Expr::exists(matching)
}

fn exact_column(column: &'static str, value: Option<impl Into<Value>>) -> Expr {
    let column = Expr::col(column);
    match value {
        Some(value) => column.eq(Expr::val(value)),
        None => column.is_null(),
    }
}

impl Reference {
    /// Reserve the exact managed identity, not a filename or digest. A retry
    /// returns the persisted state, even after release, and cannot retarget it.
    pub async fn acquire(self, pool: &Pool) -> Result<State, Error> {
        let mut tx = pool.begin().await?;
        let state = self.acquire_in(&mut tx).await?;
        tx.commit().await?;
        Ok(state)
    }

    pub(crate) async fn acquire_in(self, tx: &mut Transaction<'_>) -> Result<State, Error> {
        self.target.authorize(tx, self.profile).await?;
        let (project, revision, artifact) = self.target.ids();
        let statement = Query::insert()
            .into_table(REFERENCES)
            .columns([
                "id",
                "profile_id",
                "project_id",
                "revision_id",
                "artifact_id",
                "plate_number",
            ])
            .values_panic([
                Expr::val(self.id),
                Expr::val(self.profile),
                Expr::val(project),
                Expr::val(revision),
                Expr::val(artifact),
                Expr::val(self.target.plate_number()),
            ])
            .on_conflict(OnConflict::column("id").do_nothing().to_owned())
            .take();
        query_tx!(tx, statement, query_with, execute)?;
        self.lock(tx).await?.ok_or(Error::Conflict)
    }

    pub(crate) async fn lock(self, tx: &mut Transaction<'_>) -> Result<Option<State>, sqlx::Error> {
        let (project, revision, artifact) = self.target.ids();
        let statement = Query::select()
            .column("state")
            .from(REFERENCES)
            .and_where(Expr::col("id").eq(self.id))
            .and_where(Expr::col("profile_id").eq(self.profile))
            .and_where(Expr::col("input_id").is_null())
            .and_where(exact_column("project_id", project))
            .and_where(exact_column("revision_id", revision))
            .and_where(exact_column("artifact_id", artifact))
            .and_where(exact_column("plate_number", self.target.plate_number()))
            .lock(LockType::Update)
            .take();
        query_tx!(tx, statement, query_scalar_with, fetch_optional)
    }

    /// Reconcile an existing hold even if access was revoked after submission.
    /// A hold grants neither download rights nor permission to operate a printer.
    pub async fn apply(self, pool: &Pool, change: Change) -> Result<State, Error> {
        let mut tx = pool.begin().await?;
        let next = self.apply_in(&mut tx, change).await?;
        tx.commit().await?;
        Ok(next)
    }

    pub(crate) async fn apply_in(
        self,
        tx: &mut Transaction<'_>,
        change: Change,
    ) -> Result<State, Error> {
        // Starting new work needs current access. Reconciliation and history
        // still have to complete after the submitter loses their membership.
        if matches!(change, Change::Start) {
            self.target.authorize(tx, self.profile).await?;
        }
        let current = self.lock(tx).await?.ok_or(Error::Unavailable)?;
        let next = current.after(change)?;
        if next != current {
            let statement = Query::update()
                .table(REFERENCES)
                .value(
                    "state",
                    Expr::val(next.label()).as_enum("project_hold_state"),
                )
                .value("changed_at", clock(tx.engine()))
                .and_where(Expr::col("id").eq(self.id))
                .take();
            query_tx!(tx, statement, query_with, execute)?;
        }
        Ok(next)
    }
}
