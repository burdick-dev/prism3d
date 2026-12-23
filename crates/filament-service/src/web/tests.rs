use super::standalone_document;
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
        standalone_document(&build.0).await.expect("document"),
        "standalone entry"
    );
}

#[tokio::test]
async fn an_older_web_build_still_uses_its_only_document() {
    let build = Build::new();
    build.write("index.html", "original entry");
    assert_eq!(
        standalone_document(&build.0).await.expect("document"),
        "original entry"
    );
}

#[tokio::test]
async fn a_partial_new_build_does_not_substitute_the_bundle_manifest() {
    let build = Build::new();
    build.write("index.html", r#"<script id="prism3d-release"></script>"#);
    assert_eq!(
        standalone_document(&build.0)
            .await
            .expect_err("refuse to use a bundle manifest in standalone")
            .kind(),
        std::io::ErrorKind::Other
    );
}
