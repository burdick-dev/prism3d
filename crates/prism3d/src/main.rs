use std::env;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let url = match env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("DATABASE_URL is required");
            return ExitCode::from(1);
        }
    };

    let pool = match sqlx::PgPool::connect(&url).await {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("database connection failed: {error}");
            return ExitCode::from(1);
        }
    };

    if let Err(error) = prism3d::migrate(&pool).await {
        eprintln!("database migration failed: {error}");
        return ExitCode::from(1);
    }

    prism3d::idle_until_listener().await;
    ExitCode::SUCCESS
}
