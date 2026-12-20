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

/// A model chosen on the provider of `kind` at `address`.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Chosen {
    pub kind: Kind,
    pub address: Option<String>,
    pub model: String,
}

/// The preferred and backup models `profile` chose for `feature`.
pub async fn read(
    pool: &PgPool,
    profile: Uuid,
    feature: Feature,
) -> Result<(Option<Chosen>, Option<Chosen>), sqlx::Error> {
    let rows: Vec<(String, Chosen)> = sqlx::query_as::<_, (String, Kind, Option<String>, String)>(
        "select role, kind, address, model from ai_model_choices \
         where profile_id = $1 and feature = $2 and kind = any($3)",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(Kind::KNOWN)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(role, kind, address, model)| {
        (
            role,
            Chosen {
                kind,
                address,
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
    let (roles, kinds, addresses, models) = columns(chosen);
    sqlx::query(
        "insert into ai_model_choices (profile_id, feature, role, kind, address, model) \
         select $1, $2, role, kind, address, model \
         from unnest($3::text[], $4::text[], $5::text[], $6::text[]) \
         as chosen (role, kind, address, model)",
    )
    .bind(profile)
    .bind(feature.name())
    .bind(roles)
    .bind(kinds)
    .bind(addresses)
    .bind(models)
    .execute(&mut *change)
    .await?;
    change.commit().await
}

type Columns = (
    Vec<&'static str>,
    Vec<Kind>,
    Vec<Option<String>>,
    Vec<String>,
);

/// The choices made, as one column each for `unnest`.
fn columns(chosen: [(&'static str, Option<Chosen>); 2]) -> Columns {
    let mut columns: Columns = Default::default();
    for (role, chosen) in chosen {
        let Some(chosen) = chosen else { continue };
        columns.0.push(role);
        columns.1.push(chosen.kind);
        columns.2.push(chosen.address);
        columns.3.push(chosen.model);
    }
    columns
}
