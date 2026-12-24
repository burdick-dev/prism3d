//! A separate owner persists the authority that the placement fence must hold.

use std::{future::Future, pin::Pin};

use axum::http::HeaderMap;
use prism3d_contracts::host::identity_v1::{
    AdmissionTarget, CallerAudience, Identity, ProfileId, bind_caller_audience,
};
use sea_query::LockType;

use crate::database::expressions::lock;
use crate::permissions::Decision;

use super::*;

pub(super) struct Workshop {
    audience: CallerAudience,
    machine: Uuid,
    pool: Pool,
}

impl Workshop {
    pub(super) async fn new(pool: Pool, machine: Uuid) -> (Self, Caller) {
        grant_fixture(&pool).await;
        let (issuer, audience) = bind_caller_audience();
        (
            Self {
                audience,
                machine,
                pool,
            },
            issuer.issue(Uuid::new_v4()),
        )
    }

    fn check(&self, caller: &Caller, action: Action) -> Result<Uuid, IdentityError> {
        let profile = *self.audience.evidence::<Uuid>(caller)?;
        if action == Action::MaintainInventory
            || action
                == (Action::Assign {
                    machine: self.machine.into(),
                })
        {
            Ok(profile)
        } else {
            Err(IdentityError::Forbidden)
        }
    }

    async fn hold_grants(
        &self,
        caller: &Caller,
        actions: &[Action],
    ) -> sqlx::Result<Option<(Access, GrantHold)>> {
        let Ok(&profile) = self.audience.evidence::<Uuid>(caller) else {
            return Ok(None);
        };
        let mut guard = self.pool.begin().await?;
        for &action in actions {
            if self.check(caller, action).is_err() {
                return Ok(None);
            }
            let key = match action {
                Action::MaintainInventory => "inventory",
                Action::Assign { .. } => "assign",
                _ => return Ok(None),
            };
            let mut grant = Query::select()
                .column("enabled")
                .from("fixture_grants")
                .and_where(Expr::col("action").eq(key))
                .take();
            lock(&mut grant, guard.engine(), LockType::Share);
            let enabled: bool = query_tx!(&mut guard, grant, query_scalar_with, fetch_one)?;
            if !enabled {
                return Ok(None);
            }
        }
        Ok(Some((
            Access::Admin {
                profile,
                version: 1,
            },
            GrantHold::new(guard),
        )))
    }
}

type Answer<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for Workshop {
    fn admit<'a>(&'a self, _: &'a Caller, _: AdmissionTarget) -> Answer<'a> {
        Box::pin(async { Err(IdentityError::NotAdmitted) })
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Answer<'a> {
        Box::pin(async move {
            self.check(caller, action)
                .map(|id| Admission::Profile(id.into()))
        })
    }
}

impl Authority for Workshop {
    fn current<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<Access>> {
        Box::pin(async { Ok(None) })
    }

    fn session<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>> {
        Box::pin(async { Ok(None) })
    }

    fn hold<'a>(
        &'a self,
        caller: &'a Caller,
        actions: &'a [Action],
    ) -> Decision<'a, Option<(Access, GrantHold)>> {
        Box::pin(self.hold_grants(caller, actions))
    }

    fn recheck<'a>(&'a self, _: &'a HeaderMap, _: Action) -> Decision<'a, Option<GrantHold>> {
        Box::pin(async { Ok(None) })
    }
}

async fn grant_fixture(pool: &Pool) {
    let create = "create table fixture_grants(action text primary key, enabled bool not null)";
    match pool {
        Pool::Postgres(pool) => sqlx::query(create).execute(pool).await.map(drop),
        Pool::Sqlite(pool) => sqlx::query(create).execute(pool).await.map(drop),
    }
    .unwrap();
    let grants = Query::insert()
        .into_table("fixture_grants")
        .columns(["action", "enabled"])
        .values_panic([Expr::val("inventory"), Expr::val(true)])
        .values_panic([Expr::val("assign"), Expr::val(true)])
        .take();
    query_pool!(pool, grants, query_with, execute).unwrap();
}

pub(super) async fn assert_authority_fenced(pool: &Pool) {
    match pool {
        Pool::Postgres(pool) => {
            for action in ["inventory", "assign"] {
                let error =
                    sqlx::query("select * from fixture_grants where action = $1 for update nowait")
                        .bind(action)
                        .execute(pool)
                        .await
                        .unwrap_err();
                assert_eq!(
                    error.as_database_error().unwrap().code().as_deref(),
                    Some("55P03")
                );
            }
        }
        Pool::Sqlite(_) => assert_sqlite_busy(pool).await,
    }
}
