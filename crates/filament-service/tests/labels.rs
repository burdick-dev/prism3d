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
async fn a_spools_label_opens_the_spool_by_its_short_link_and_saves_under_its_code() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    let view = service
        .fetch(&format!("/api/filament/labels/spools/{code}.png"))
        .await;
    assert_eq!(view.status(), 200);
    assert_eq!(header(&view, "content-type"), "image/png");
    assert!(header(&view, "content-disposition").starts_with("inline"));
    let png = view.bytes().await.expect("bytes");
    assert_eq!(
        scan(&png),
        format!("https://prism3d.example/filament/s/{code}")
    );

    // The choices change what is drawn, and the defaults are the ones the address leaves out.
    let code = &code;
    let fetch_png = |query: &'static str| {
        let service = &service;
        async move {
            let answer = service
                .fetch(&format!("/api/filament/labels/spools/{code}.png{query}"))
                .await;
            assert_eq!(answer.status(), 200);
            answer.bytes().await.expect("bytes")
        }
    };
    assert_eq!(
        fetch_png("?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber").await,
        png
    );
    assert_ne!(fetch_png("?slot4=empty").await, png);
    assert_ne!(fetch_png("?slot4=home").await, png, "Home is offered");
    assert_ne!(fetch_png("?rgb=none").await, png);

    let saved = service
        .fetch(&format!(
            "/api/filament/labels/spools/{code}.pdf?slot4=empty&rgb=none&download=1"
        ))
        .await;
    assert_eq!(saved.status(), 200);
    assert_eq!(header(&saved, "content-type"), "application/pdf");
    assert_eq!(
        header(&saved, "content-disposition"),
        format!(
            "attachment; filename=\"spool-{}-label.pdf\"",
            code.to_lowercase()
        )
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
    let home = service.fetch(&format!("{color}.png?slot4=home")).await;
    assert_eq!(home.status(), 400);
    // A label prints only what stays true as the spool is used or moved: no grams left.
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    for slot in ["net", "place"] {
        let refused = service
            .fetch(&format!(
                "/api/filament/labels/spools/{code}.png?slot4={slot}"
            ))
            .await;
        assert_eq!(refused.status(), 400, "{slot}");
    }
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
    let (status, dry_box) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Dry cabinet", "kind": "cabinet", "columns": 1, "rows": 2 }),
        )
        .await;
    assert_eq!(status, 201, "{dry_box}");
    let dry_box = dry_box["id"].as_str().expect("id");
    let code: String = sqlx::query_scalar("select code from places where id = $1::uuid")
        .bind(dry_box)
        .fetch_one(&service.pool)
        .await
        .expect("code");

    // By its code, and by its id, as a page from before place codes asks: either opens it by code.
    for key in [code.as_str(), dry_box] {
        let view = service
            .fetch(&format!("/api/filament/labels/places/{key}.png"))
            .await;
        assert_eq!(view.status(), 200, "{key}");
        assert_eq!(header(&view, "content-type"), "image/png");
        let png = view.bytes().await.expect("bytes");
        assert_eq!(
            scan(&png),
            format!("https://prism3d.example/filament/places/{code}")
        );
    }

    let pdf = service
        .fetch(&format!(
            "/api/filament/labels/places/{dry_box}.pdf?download"
        ))
        .await;
    assert_eq!(header(&pdf, "content-type"), "application/pdf");
    assert_eq!(
        header(&pdf, "content-disposition"),
        "attachment; filename=\"place-dry-cabinet-label.pdf\""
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

/// The part of a PNG label below its code and left of its QR code, which a preview draws as
/// the spool's label will be: a spool has no code until it is added, and its QR code opens it.
fn body(png: &[u8]) -> Vec<u8> {
    let pixmap = Pixmap::decode_png(png).expect("png");
    let width = pixmap.width() as usize;
    // The code's line ends 37 dots down; the QR code's box starts 216 dots across.
    let (top, right) = (37, 216);
    pixmap
        .data()
        .chunks(width * 4)
        .skip(top)
        .flat_map(|row| row[..right * 4].to_vec())
        .collect()
}

/// The label previewed at `query`, as Add a spool shows it before saving.
async fn preview(service: &support::Service, query: &str) -> Vec<u8> {
    let answer = service
        .fetch(&format!("/api/filament/labels/new/spool.png?{query}"))
        .await;
    assert_eq!(answer.status(), 200);
    body(&answer.bytes().await.expect("bytes"))
}

async fn add_place(service: &support::Service, form: serde_json::Value) -> String {
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["id"].as_str().expect("id").to_string()
}

/// Spool `code`'s label at `query`, as its preview draws it.
async fn label_at(service: &support::Service, code: &str, query: &str) -> Vec<u8> {
    let answer = service
        .fetch(&format!("/api/filament/labels/spools/{code}.png{query}"))
        .await;
    assert_eq!(answer.status(), 200);
    body(&answer.bytes().await.expect("bytes"))
}

/// Spool `code`'s label with its home in the last slot.
async fn home_label(service: &support::Service, code: &str) -> Vec<u8> {
    label_at(service, code, "?slot4=home").await
}

async fn label(service: &support::Service, code: &str) -> Vec<u8> {
    label_at(service, code, "").await
}

#[tokio::test]
async fn the_label_previewed_before_saving_prints_the_home_the_spool_gets() {
    let service = service().await;
    let shelf = add_place(&service, json!({ "name": "Cube shelf", "kind": "shelf" })).await;
    let dryer = add_place(&service, json!({ "name": "Dry box 2", "kind": "dryer" })).await;
    // A shelf chosen on the form becomes the spool's home, which the label prints when Home is
    // picked.
    let shown = preview(
        &service,
        &format!("color={BASIC_RED}&grams=1000&place={shelf}&slot4=home"),
    )
    .await;
    let code = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
            "place_id": shelf,
        }))
        .await;
    assert_eq!(shown, home_label(&service, &code).await);
    // Moved to the dryer, it is still the label of the shelf it lives on.
    let (status, _) = service
        .send(
            reqwest::Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(json!({ "place_id": dryer })),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        shown,
        home_label(&service, &code).await,
        "a moved spool keeps its home"
    );

    // A dryer is not a home: the spool has none, and the label prints the dash, as does a place
    // that is not there.
    let homeless = preview(
        &service,
        &format!("color={BASIC_RED}&grams=1000&place={dryer}&slot4=home"),
    )
    .await;
    assert_ne!(homeless, shown);
    let gone = format!(
        "color={BASIC_RED}&grams=1000&place={}&slot4=home",
        uuid::Uuid::new_v4()
    );
    assert_eq!(preview(&service, &gone).await, homeless);
    let dried = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
            "place_id": dryer,
        }))
        .await;
    assert_eq!(homeless, home_label(&service, &dried).await);
}

#[tokio::test]
async fn another_like_this_and_a_custom_spool_preview_the_labels_they_get() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    // Another like this keeps the spool's own values, on the label too.
    let (status, _) = service
        .send(
            reqwest::Method::PATCH,
            &format!("/api/filament/spools/{code}/details"),
            Some(json!({ "color.name": "Brick" })),
        )
        .await;
    assert_eq!(status, 200);
    let shown = preview(
        &service,
        &format!("color={BASIC_RED}&grams=1000&like={code}"),
    )
    .await;
    assert_ne!(
        shown,
        preview(&service, &format!("color={BASIC_RED}&grams=1000")).await,
        "the edited colour name is drawn"
    );
    let like = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
            "like": code,
        }))
        .await;
    assert_eq!(shown, label(&service, &like).await);

    let values = json!({ "brand": "Mine", "filament.name": "Silk", "filament.material": "PLA",
        "color.name": "Dark Gray", "color.hex": "4a4a4a" });
    let custom = json!({ "from": null, "values": values });
    let query = format!(
        "custom={}&grams=750",
        urlencoding::encode(&custom.to_string())
    );
    let shown = preview(&service, &query).await;
    let code = service
        .add(json!({
            "custom": custom, "starting_weight_grams": 750, "bought_as": "spool",
            "size": { "weight": 750, "diameter": 1.75, "refill": false },
        }))
        .await;
    assert_eq!(shown, label(&service, &code).await);
}

#[tokio::test]
async fn a_preview_draws_what_the_form_has_so_far() {
    let service = service().await;
    // Nothing chosen yet, or a custom spool still without a brand, is still drawn.
    preview(&service, "").await;
    let custom = urlencoding::encode(r#"{"from":null,"values":{"color.name":"Red"}}"#);
    preview(&service, &format!("custom={custom}")).await;
    // Its QR code is as big as the spool's will be, but opens no spool: no code has a 0.
    let png = service
        .fetch(&format!(
            "/api/filament/labels/new/spool.png?color={BASIC_RED}"
        ))
        .await;
    assert_eq!(
        scan(&png.bytes().await.expect("bytes")),
        "https://prism3d.example/filament/s/00000"
    );

    let other = service.fetch("/api/filament/labels/new/other.svg").await;
    assert_eq!(other.status(), 404);
    let unreadable = service
        .fetch("/api/filament/labels/new/spool.svg?custom=nope")
        .await;
    assert_eq!(unreadable.status(), 422);
    let missing = service
        .fetch(&format!(
            "/api/filament/labels/new/spool.svg?color={BASIC_RED}&like=999"
        ))
        .await;
    assert_eq!(missing.status(), 422);
}
