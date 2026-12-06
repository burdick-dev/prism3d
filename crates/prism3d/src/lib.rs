use sqlx::PgPool;

/// Applies pending SQL migrations. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!().run(pool).await?;
    Ok(())
}

/// Keeps the process up after migrations until a listener exists.
///
/// A clean exit would look like a successful server to a supervisor and would
/// restart in a loop. The workshop screen replaces this wait with the real serve loop.
pub async fn idle_until_listener() {
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::task::Context;
    use std::task::Poll;
    use std::task::Waker;

    use super::idle_until_listener;

    #[test]
    fn server_does_not_finish_after_migration() {
        let mut waiting = std::pin::pin!(idle_until_listener());
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(waiting.as_mut().poll(&mut context), Poll::Pending));
    }
}
