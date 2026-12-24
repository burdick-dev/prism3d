use rust_decimal::Decimal;
use sqlx::{Decode, Postgres, Sqlite, Type, error::BoxDynError};

/// Keep decimals in the domain model. PostgreSQL uses NUMERIC; SQLite's
/// numeric affinities may return INTEGER or REAL, and exact revisions use TEXT.
pub(crate) struct Stored<T>(pub T);

impl Type<Postgres> for Stored<Decimal> {
    fn type_info() -> <Postgres as sqlx::Database>::TypeInfo {
        Decimal::type_info()
    }
}

impl Decode<'_, Postgres> for Stored<Decimal> {
    fn decode(value: <Postgres as sqlx::Database>::ValueRef<'_>) -> Result<Self, BoxDynError> {
        Decimal::decode(value).map(Self)
    }
}

impl Type<Sqlite> for Stored<Decimal> {
    fn type_info() -> <Sqlite as sqlx::Database>::TypeInfo {
        <f64 as Type<Sqlite>>::type_info()
    }

    fn compatible(ty: &<Sqlite as sqlx::Database>::TypeInfo) -> bool {
        <f64 as Type<Sqlite>>::compatible(ty)
            || <i64 as Type<Sqlite>>::compatible(ty)
            || <String as Type<Sqlite>>::compatible(ty)
    }
}

impl Decode<'_, Sqlite> for Stored<Decimal> {
    fn decode(value: <Sqlite as sqlx::Database>::ValueRef<'_>) -> Result<Self, BoxDynError> {
        use sqlx::ValueRef;
        let ty = value.type_info();
        let decimal = if <String as Type<Sqlite>>::compatible(&ty) {
            <String as Decode<Sqlite>>::decode(value)?.parse()?
        } else if <i64 as Type<Sqlite>>::compatible(&ty) {
            Decimal::from(<i64 as Decode<Sqlite>>::decode(value)?)
        } else {
            Decimal::try_from(<f64 as Decode<Sqlite>>::decode(value)?)?.round_dp(3)
        };
        Ok(Self(decimal))
    }
}

impl<DB: sqlx::Database> Type<DB> for Stored<Option<Decimal>>
where
    Stored<Decimal>: Type<DB>,
{
    fn type_info() -> DB::TypeInfo {
        <Stored<Decimal> as Type<DB>>::type_info()
    }

    fn compatible(ty: &DB::TypeInfo) -> bool {
        <Stored<Decimal> as Type<DB>>::compatible(ty)
    }
}

impl<'r, DB: sqlx::Database> Decode<'r, DB> for Stored<Option<Decimal>>
where
    Stored<Decimal>: Decode<'r, DB>,
{
    fn decode(value: DB::ValueRef<'r>) -> Result<Self, BoxDynError> {
        Option::<Stored<Decimal>>::decode(value).map(|value| Self(value.map(|value| value.0)))
    }
}

impl From<Stored<Decimal>> for Decimal {
    fn from(value: Stored<Decimal>) -> Self {
        value.0
    }
}

impl From<Stored<Option<Decimal>>> for Option<Decimal> {
    fn from(value: Stored<Option<Decimal>>) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests;
