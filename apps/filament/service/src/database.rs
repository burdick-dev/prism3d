use crate::history::Change;

/// Set isolation on an existing transaction before its first read, so related queries
/// all see the same data even when a writer commits while they are in progress.
pub(crate) async fn read_snapshot(tx: &mut Change<'_>) -> sqlx::Result<()> {
    // SeaQuery does not model transaction-control statements.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut **tx)
        .await?;
    Ok(())
}
