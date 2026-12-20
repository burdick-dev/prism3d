//! Keeping each profile's model choices: a preferred model and an optional backup per feature,
//! each on a connection, replaced together. A connection's removal takes its choices with it.
//!
//! A change runs in one transaction that first takes the profile's lock for the feature, so two
//! changes to different roles never undo each other. It then holds a share lock on each connection
//! it keeps or chooses before reading the choices, so a move or removal running meanwhile finishes
//! first and the read sees the choices it took, and one that starts later waits for the change.

use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

use super::Kind;

/// A feature a person chooses models for.
#[derive(Debug, Clone, Copy)]
pub enum Feature {
    Invoice,
}

impl Feature {
    fn name(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
        }
    }
}

/// A model chosen on the connection `provider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub provider: Uuid,
    pub model: String,
}

/// A choice with the connection it is on: whose it is, its kind and address.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Held {
    pub role: String,
    pub provider: Uuid,
    pub kind: Kind,
    pub address: Option<String>,
    /// Whether the connection is the workshop's rather than the person's own.
    pub shared: bool,
    pub model: String,
}

impl Held {
    pub fn chosen(&self) -> Chosen {
        Chosen {
            provider: self.provider,
            model: self.model.clone(),
        }
    }
}

/// Starts a change to `profile`'s choices for `feature`, once no other change to them is running.
pub async fn begin(
    pool: &PgPool,
    profile: Uuid,
    feature: Feature,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut change = pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text || ':' || $2, 0))")
        .bind(profile)
        .bind(feature.name())
        .execute(&mut *change)
        .await?;
    Ok(change)
}

/// The preferred and backup models `profile` chose for `feature`. A backup whose preferred model
/// went with its connection is the preferred one now.
pub async fn read(
    connection: &mut PgConnection,
    profile: Uuid,
    feature: Feature,
) -> Result<(Option<Held>, Option<Held>), sqlx::Error> {
    let held: Vec<Held> = sqlx::query_as(
        "select c.role, c.provider_id as provider, p.kind, p.address, \
         p.owner_id is null as shared, c.model \
         from ai_model_choices c join ai_providers p on p.id = c.provider_id \
         where c.profile_id = $1 and c.feature = $2 and p.kind = any($3)",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(Kind::KNOWN)
    .fetch_all(connection)
    .await?;
    let take = |wanted: &str| held.iter().find(|held| held.role == wanted).cloned();
    Ok(promoted(take("preferred"), take("backup")))
}

/// Holds the connections `profile`'s choices for `feature` are on until the change ends. A move or
/// removal that was running has finished by then, so a read after this sees the choices it took.
pub async fn hold(
    change: &mut PgConnection,
    profile: Uuid,
    feature: Feature,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "select 1 from ai_providers where id in \
         (select provider_id from ai_model_choices where profile_id = $1 and feature = $2) \
         for share",
    )
    .bind(profile)
    .bind(feature.name())
    .execute(change)
    .await
    .map(drop)
}

/// Which of `ids` are connections `profile` may use, each held until the transaction ends.
pub async fn usable(
    connection: &mut PgConnection,
    profile: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "select id from ai_providers where id = any($1) and kind = any($2) \
         and (owner_id = $3 or owner_id is null) for share",
    )
    .bind(ids)
    .bind(Kind::KNOWN)
    .bind(profile)
    .fetch_all(connection)
    .await
}

/// A backup without a preferred model becomes the preferred one.
pub fn promoted<T>(preferred: Option<T>, backup: Option<T>) -> (Option<T>, Option<T>) {
    match preferred {
        Some(preferred) => (Some(preferred), backup),
        None => (backup, None),
    }
}

/// Replaces `profile`'s choices for `feature` with `preferred` and `backup`. A choice on a kind a
/// newer version added stays unless its role is given a choice here.
pub async fn save(
    change: &mut PgConnection,
    profile: Uuid,
    feature: Feature,
    preferred: Option<Chosen>,
    backup: Option<Chosen>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "delete from ai_model_choices c using ai_providers p \
         where p.id = c.provider_id and c.profile_id = $1 and c.feature = $2 and p.kind = any($3)",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(Kind::KNOWN)
    .execute(&mut *change)
    .await?;
    let chosen = [("preferred", preferred), ("backup", backup)];
    let (roles, providers, models) = columns(chosen);
    sqlx::query(
        "insert into ai_model_choices (profile_id, feature, role, provider_id, model) \
         select $1, $2, role, provider_id, model \
         from unnest($3::text[], $4::uuid[], $5::text[]) as chosen (role, provider_id, model) \
         on conflict (profile_id, feature, role) do update \
         set provider_id = excluded.provider_id, model = excluded.model, updated_at = now()",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(roles)
    .bind(providers)
    .bind(models)
    .execute(change)
    .await
    .map(drop)
}

/// Removes every choice on the connection `provider`, for everyone who made one.
pub async fn forget(change: &mut PgConnection, provider: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("delete from ai_model_choices where provider_id = $1")
        .bind(provider)
        .execute(change)
        .await
        .map(drop)
}

/// The choices made, as one column each for `unnest`.
fn columns(
    chosen: [(&'static str, Option<Chosen>); 2],
) -> (Vec<&'static str>, Vec<Uuid>, Vec<String>) {
    chosen
        .into_iter()
        .filter_map(|(role, chosen)| Some((role, chosen?)))
        .map(|(role, chosen)| (role, chosen.provider, chosen.model))
        .fold(
            Default::default(),
            |(mut roles, mut providers, mut models), (role, provider, model)| {
                roles.push(role);
                providers.push(provider);
                models.push(model);
                (roles, providers, models)
            },
        )
}
