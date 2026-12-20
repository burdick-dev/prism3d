//! Keeping each profile's model choices: a preferred model and an optional backup per feature,
//! replaced together.

use sqlx::PgPool;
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

/// A model chosen on the provider of `kind` at `address`: the workshop's when `shared`, else the
/// person's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub kind: Kind,
    pub address: Option<String>,
    pub shared: bool,
    pub model: String,
}

/// The preferred and backup models `profile` chose for `feature`.
pub async fn read(
    pool: &PgPool,
    profile: Uuid,
    feature: Feature,
) -> Result<(Option<Chosen>, Option<Chosen>), sqlx::Error> {
    let rows: Vec<(String, Chosen)> = sqlx::query_as::<_, Row>(
        "select role, kind, address, shared, model from ai_model_choices \
         where profile_id = $1 and feature = $2 and kind = any($3)",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(Kind::KNOWN)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(role, kind, address, shared, model)| {
        (
            role,
            Chosen {
                kind,
                address,
                shared,
                model,
            },
        )
    })
    .collect();
    let take = |wanted: &str| {
        rows.iter()
            .find(|(role, _)| role == wanted)
            .map(|(_, chosen)| chosen.clone())
    };
    Ok((take("preferred"), take("backup")))
}

/// Replaces `profile`'s choices for `feature` with `preferred` and `backup`, in one transaction.
pub async fn save(
    pool: &PgPool,
    profile: Uuid,
    feature: Feature,
    preferred: Option<Chosen>,
    backup: Option<Chosen>,
) -> Result<(), sqlx::Error> {
    let mut change = pool.begin().await?;
    sqlx::query("delete from ai_model_choices where profile_id = $1 and feature = $2")
        .bind(profile)
        .bind(feature.name())
        .execute(&mut *change)
        .await?;
    let chosen = [("preferred", preferred), ("backup", backup)];
    let columns = columns(chosen);
    sqlx::query(
        "insert into ai_model_choices (profile_id, feature, role, kind, address, shared, model) \
         select $1, $2, role, kind, address, shared, model \
         from unnest($3::text[], $4::text[], $5::text[], $6::bool[], $7::text[]) \
         as chosen (role, kind, address, shared, model)",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(columns.roles)
    .bind(columns.kinds)
    .bind(columns.addresses)
    .bind(columns.shared)
    .bind(columns.models)
    .execute(&mut *change)
    .await?;
    change.commit().await
}

type Row = (String, Kind, Option<String>, bool, String);

/// The choices made, as one column each for `unnest`.
#[derive(Default)]
struct Columns {
    roles: Vec<&'static str>,
    kinds: Vec<Kind>,
    addresses: Vec<Option<String>>,
    shared: Vec<bool>,
    models: Vec<String>,
}

fn columns(chosen: [(&'static str, Option<Chosen>); 2]) -> Columns {
    let mut columns = Columns::default();
    for (role, chosen) in chosen.into_iter().filter_map(|(role, c)| Some((role, c?))) {
        columns.roles.push(role);
        columns.kinds.push(chosen.kind);
        columns.addresses.push(chosen.address);
        columns.shared.push(chosen.shared);
        columns.models.push(chosen.model);
    }
    columns
}
