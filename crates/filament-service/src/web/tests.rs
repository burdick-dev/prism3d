use super::document::{DOCUMENT_LIMIT, standalone};
use std::io::ErrorKind;
use std::path::PathBuf;

struct Build(PathBuf);

impl Build {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("filament-release-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).expect("temporary web root");
        Self(root)
    }

    fn write(&self, file: &str, content: &str) {
        std::fs::write(self.0.join(file), content).expect("build document");
    }
}

impl Drop for Build {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn a_standalone_build_uses_the_standalone_document_not_the_bundle() {
    let build = Build::new();
    build.write("index.html", "bundle entry");
    build.write("standalone.html", "standalone entry");
    assert_eq!(
        standalone(&build.0).await.expect("document"),
        "standalone entry"
    );
}

#[tokio::test]
async fn an_older_web_build_still_uses_its_only_document() {
    let build = Build::new();
    build.write("index.html", "original entry");
    assert_eq!(
        standalone(&build.0).await.expect("document"),
        "original entry"
    );
}

#[tokio::test]
async fn a_partial_new_build_does_not_substitute_the_bundle_manifest() {
    let build = Build::new();
    build.write("index.html", r#"<script id="prism3d-release"></script>"#);
    assert_eq!(
        standalone(&build.0)
            .await
            .expect_err("refuse to use a bundle manifest in standalone")
            .kind(),
        ErrorKind::InvalidData
    );
}

#[tokio::test]
async fn a_build_with_no_entry_is_absent() {
    let build = Build::new();
    assert_eq!(
        standalone(&build.0).await.expect_err("no entry").kind(),
        ErrorKind::NotFound
    );
}

#[tokio::test]
async fn an_overlong_standalone_entry_is_rejected_not_replaced_with_the_legacy_entry() {
    let build = Build::new();
    build.write("index.html", "original entry");
    let at_limit =
        "a".repeat(usize::try_from(DOCUMENT_LIMIT).expect("document limit fits in usize"));
    build.write("standalone.html", &at_limit);
    assert_eq!(standalone(&build.0).await.expect("within limit"), at_limit);
    build.write("standalone.html", &(at_limit + "x"));
    assert_eq!(
        standalone(&build.0)
            .await
            .expect_err("overlong entry")
            .kind(),
        ErrorKind::InvalidData
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_document_cannot_resolve_outside_its_packaged_build() {
    let build = Build::new();
    let outside = Build::new();
    outside.write("elsewhere.html", "outside this build");
    build.write("index.html", "original entry");
    std::os::unix::fs::symlink(
        outside.0.join("elsewhere.html"),
        build.0.join("standalone.html"),
    )
    .expect("link to file outside the build");
    assert_eq!(
        standalone(&build.0)
            .await
            .expect_err("outside entry cannot be served or ignored")
            .kind(),
        ErrorKind::InvalidData
    );
}
