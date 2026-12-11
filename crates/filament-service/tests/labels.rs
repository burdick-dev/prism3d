//! Catalog and library labels and place codes over HTTP (ADR 0017): each address answers its
//! file type, and the QR code opens the right Prism3D page.

// The labels need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use resvg::tiny_skia::Pixmap;
use serde_json::json;
use support::BASIC_RED;
use support::service;

/// The text of the QR code in a PNG label, read the way a phone would.
fn scan(png: &[u8]) -> String {
    let pixmap = Pixmap::decode_png(png).expect("png");
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let pixels = pixmap.data().to_vec();
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        pixels[(y * width + x) * 4]
    });
    let grids = image.detect_grids();
    assert_eq!(grids.len(), 1, "one QR code");
    grids[0].decode().expect("decodes").1
}

fn header(response: &reqwest::Response, name: &str) -> String {
    response.headers()[name]
        .to_str()
        .expect("header")
        .to_string()
}

#[tokio::test]
async fn a_spools_label_opens_the_spool_by_its_short_link_and_saves_under_its_number() {
    let service = service().await;
    let number = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    let view = service
        .fetch(&format!("/api/filament/labels/spools/{number}.png"))
        .await;
    assert_eq!(view.status(), 200);
    assert_eq!(header(&view, "content-type"), "image/png");
    assert!(header(&view, "content-disposition").starts_with("inline"));
    let png = view.bytes().await.expect("bytes");
    assert_eq!(
        scan(&png),
        format!("https://prism3d.example/filament/s/{number}")
    );

    // The choices change what is drawn, and the defaults are the ones the address leaves out.
    let fetch_png = |query: &'static str| {
        let service = &service;
        async move {
            let answer = service
                .fetch(&format!("/api/filament/labels/spools/{number}.png{query}"))
                .await;
            assert_eq!(answer.status(), 200);
            answer.bytes().await.expect("bytes")
        }
    };
    assert_eq!(
        fetch_png("?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=net").await,
        png
    );
    assert_ne!(fetch_png("?slot4=empty").await, png);
    assert_ne!(fetch_png("?rgb=none").await, png);

    let saved = service
        .fetch(&format!(
            "/api/filament/labels/spools/{number}.pdf?slot4=empty&rgb=none&download=1"
        ))
        .await;
    assert_eq!(saved.status(), 200);
    assert_eq!(header(&saved, "content-type"), "application/pdf");
    assert_eq!(
        header(&saved, "content-disposition"),
        format!("attachment; filename=\"spool-{number}-label.pdf\"")
    );
}

#[tokio::test]
async fn a_colors_label_opens_the_colors_page_in_every_file_type() {
    let service = service().await;
    let path = format!("/api/filament/labels/colors/{BASIC_RED}");

    let png = service.fetch(&format!("{path}.png")).await;
    assert_eq!(png.status(), 200);
    let png = png.bytes().await.expect("bytes");
    assert_eq!(
        scan(&png),
        format!("https://prism3d.example/filament/catalog/colors/{BASIC_RED}")
    );
    let svg = service.fetch(&format!("{path}.svg?download")).await;
    assert_eq!(header(&svg, "content-type"), "image/svg+xml");
    assert_eq!(
        header(&svg, "content-disposition"),
        "attachment; filename=\"bambu-lab-pla-basic-red-label.svg\""
    );
}

#[tokio::test]
async fn a_label_refuses_choices_it_cannot_print_and_labels_that_do_not_exist() {
    let service = service().await;
    let color = format!("/api/filament/labels/colors/{BASIC_RED}");
    // Only a spool has filament left to print.
    let net = service.fetch(&format!("{color}.png?slot4=net")).await;
    assert_eq!(net.status(), 400);
    let rgb = service.fetch(&format!("{color}.png?rgb=purple")).await;
    assert_eq!(rgb.status(), 400);

    let no_file_type = service.fetch(&format!("{color}.gif")).await;
    assert_eq!(no_file_type.status(), 404);
    let no_spool = service
        .fetch("/api/filament/labels/spools/999999.png")
        .await;
    assert_eq!(no_spool.status(), 404);
    let no_color = service
        .fetch("/api/filament/labels/colors/nothing.png")
        .await;
    assert_eq!(no_color.status(), 404);
}

#[tokio::test]
async fn a_place_code_opens_the_places_page_and_saves_under_its_name() {
    let service = service().await;
    let (status, rack) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Rack C", "kind": "shelf" }),
        )
        .await;
    assert_eq!(status, 201, "{rack}");
    let rack = rack["id"].as_str().expect("id").to_string();
    let (status, dry_box) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Dry box 1", "kind": "shelf", "parent_id": rack }),
        )
        .await;
    assert_eq!(status, 201, "{dry_box}");
    let dry_box = dry_box["id"].as_str().expect("id");

    let view = service
        .fetch(&format!("/api/filament/labels/places/{dry_box}.png"))
        .await;
    assert_eq!(view.status(), 200);
    assert_eq!(header(&view, "content-type"), "image/png");
    let png = view.bytes().await.expect("bytes");
    assert_eq!(
        scan(&png),
        format!("https://prism3d.example/filament/places/{dry_box}")
    );

    let pdf = service
        .fetch(&format!(
            "/api/filament/labels/places/{dry_box}.pdf?download"
        ))
        .await;
    assert_eq!(header(&pdf, "content-type"), "application/pdf");
    assert_eq!(
        header(&pdf, "content-disposition"),
        "attachment; filename=\"place-rack-c-dry-box-1-label.pdf\""
    );

    let nobody = uuid::Uuid::new_v4();
    let missing = service
        .fetch(&format!("/api/filament/labels/places/{nobody}.png"))
        .await;
    assert_eq!(missing.status(), 404);
    let not_an_id = service
        .fetch("/api/filament/labels/places/rack-c.png")
        .await;
    assert_eq!(not_an_id.status(), 404);
}
