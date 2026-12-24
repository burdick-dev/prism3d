//! Spool, catalog color and place labels through the public API (#123 step 6, ADR 0021): the
//! same labels the app draws, as PNG, SVG or PDF, with the choices a client names.

use crate::support;

use reqwest::Method;
use resvg::usvg::Options;
use resvg::usvg::Resolvers;
use resvg::usvg::Tree;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::public;
use support::public::Answer;
use support::public::Call;
use support::service;

const SPOOL: &str = "/labels/spools/{code}";
const COLOR: &str = "/labels/colors/{color_id}";
const PLACE: &str = "/labels/places/{place_code}";

async fn label(service: &Service, token: &str, template: &str, path: &str) -> Answer {
    public::call(service, token, Call::new(Method::GET, template, path)).await
}

#[tokio::test]
async fn a_spool_color_and_place_label_is_drawn_as_the_file_asked_for() {
    let service = service().await;
    let client = public::client(&service, &["labels:read"]).await;
    let token = client.token.as_str();
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let (status, shelf) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Shelf A", "kind": "shelf", "columns": 1, "rows": 1 }),
        )
        .await;
    assert_eq!(status, 201, "{shelf}");
    let place = shelf["code"].as_str().expect("code");

    let png = label(&service, token, SPOOL, &format!("/labels/spools/{code}")).await;
    assert_eq!(png.status, 200, "{}", png.body);
    assert_eq!(png.header("content-type"), "image/png");
    assert!(png.bytes.starts_with(b"\x89PNG"));
    let svg = label(
        &service,
        token,
        SPOOL,
        &format!("/labels/spools/{code}?format=svg&rgb=none&slots=nozzle,bed,dry,home"),
    )
    .await;
    assert_eq!(svg.header("content-type"), "image/svg+xml");
    let drawn = Tree::from_str(
        svg.body.as_str().expect("svg"),
        &Options::default(),
        &Resolvers::default(),
    )
    .expect("an SVG document");
    let millimetres = |pixels: f32| (pixels * 25.4 / 96.0).round();
    let size = drawn.size();
    assert_eq!(
        (millimetres(size.width()), millimetres(size.height())),
        (40.0, 30.0),
        "the label's size"
    );
    let pdf = label(
        &service,
        token,
        COLOR,
        &format!("/labels/colors/{BASIC_RED}?format=pdf"),
    )
    .await;
    assert_eq!(pdf.status, 200);
    assert!(pdf.bytes.starts_with(b"%PDF"));
    let place_code = label(
        &service,
        token,
        PLACE,
        &format!("/labels/places/{}", place.to_lowercase()),
    )
    .await;
    assert_eq!(place_code.status, 200);
    assert_eq!(place_code.header("content-type"), "image/png");
}

#[tokio::test]
async fn a_label_is_refused_a_wrong_choice_an_unknown_code_and_a_client_without_its_scope() {
    let service = service().await;
    let client = public::client(&service, &["labels:read"]).await;
    let token = client.token.as_str();
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    let wrong = label(
        &service,
        token,
        SPOOL,
        &format!("/labels/spools/{code}?format=gif&slots=home"),
    )
    .await;
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let home = label(
        &service,
        token,
        COLOR,
        &format!("/labels/colors/{BASIC_RED}?slots=nozzle,bed,dry,home"),
    )
    .await;
    assert_eq!(
        home.status, 422,
        "only a spool's label shows its home: {}",
        home.body
    );
    assert_eq!(
        label(&service, token, SPOOL, "/labels/spools/ZZZZZ")
            .await
            .status,
        404
    );
    assert_eq!(
        label(&service, token, COLOR, "/labels/colors/unknown")
            .await
            .status,
        404
    );
    assert_eq!(
        label(&service, token, PLACE, "/labels/places/ZZZ")
            .await
            .status,
        404
    );
    assert_eq!(
        label(&service, token, PLACE, "/labels/places/ZZZ?format=jpg")
            .await
            .status,
        422
    );

    let reader = public::client(&service, &["spools:read"]).await;
    let denied = label(
        &service,
        &reader.token,
        SPOOL,
        &format!("/labels/spools/{code}"),
    )
    .await;
    assert_eq!(denied.status, 403);
}
