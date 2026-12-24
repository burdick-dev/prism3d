use rust_decimal::Decimal;
use sqlx::{Connection, Error, Row, Sqlite, SqliteConnection, Type};

use super::Stored;

#[tokio::test]
async fn sqlite_integer_decimals_keep_precision_beyond_the_real_boundary() {
    let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
    let stored: Stored<Decimal> = sqlx::query_scalar("select 9007199254740993")
        .fetch_one(&mut db)
        .await
        .unwrap();

    assert_eq!(
        Decimal::from(stored),
        Decimal::from(9_007_199_254_740_993_i64)
    );
}

#[tokio::test]
async fn sqlite_revision_decimals_keep_null_and_all_twenty_text_digits() {
    let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
    let (revision, missing): (Stored<Option<Decimal>>, Stored<Option<Decimal>>) =
        sqlx::query_as("select cast(? as text), null")
            .bind("18446744073709551615")
            .fetch_one(&mut db)
            .await
            .unwrap();

    assert_eq!(Option::from(revision), Some(Decimal::from(u64::MAX)));
    assert_eq!(Option::<Decimal>::from(missing), None);
}

#[tokio::test]
async fn sqlite_decimal_types_advertise_real_and_refuse_blob_columns() {
    let real = <f64 as Type<Sqlite>>::type_info();
    assert_eq!(<Stored<Decimal> as Type<Sqlite>>::type_info(), real);
    assert_eq!(<Stored<Option<Decimal>> as Type<Sqlite>>::type_info(), real);

    let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
    let row = sqlx::query("select x'31' as revision")
        .fetch_one(&mut db)
        .await
        .unwrap();
    for outcome in [
        row.try_get::<Stored<Decimal>, _>(0)
            .map(Decimal::from)
            .map(Some),
        row.try_get::<Stored<Option<Decimal>>, _>(0)
            .map(Option::from),
    ] {
        assert!(
            matches!(&outcome, Err(Error::ColumnDecode { index, .. }) if index == "0"),
            "{outcome:?}"
        );
    }
}
