//! Shared JPEG fixture for manual checks, observed preparation and staged reviews.
#[path = "plate_scene.rs"]
mod scene;
use scene::{area, picture};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Camera {
    pub scene: AtomicUsize,
    pub count: AtomicUsize,
    pub waiting: Notify,
    pub release: Notify,
}

impl Camera {
    pub async fn serve() -> (Arc<Self>, prism3d::Cameras, String) {
        let camera = Arc::new(Self::default());
        let selected = camera.clone();
        let router = axum::Router::new().route(
            "/plate.jpg",
            axum::routing::get(move || async move {
                selected.count.fetch_add(1, Ordering::SeqCst);
                let scene = selected.scene.load(Ordering::SeqCst);
                if scene == 3 {
                    selected.waiting.notify_one();
                    selected.release.notified().await;
                }
                let bytes = if scene == 4 { vec![] } else { picture(scene) };
                ([("content-type", "image/jpeg")], bytes)
            }),
        );
        let addr: std::net::SocketAddr = crate::common::serve_fake(router).await.parse().unwrap();
        let cameras = prism3d::Cameras::with_fixture(std::time::Duration::ZERO, addr);
        (
            camera,
            cameras,
            format!("http://camera.invalid:{}/plate.jpg", addr.port()),
        )
    }

    pub async fn configure(pool: &sqlx::PgPool, id: uuid::Uuid, url: &str) {
        sqlx::query("insert into plate_references(printer_id,name,image) values($1,'Daylight',$2)")
            .bind(id)
            .bind(picture(0))
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("update printers set camera_url=$2,plate_check_area=$3,pre_print_enabled=true where id=$1")
            .bind(id).bind(url).bind(area()).execute(pool).await.unwrap();
    }
}
