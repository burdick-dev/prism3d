fn main() {
    // sqlx::migrate! embeds migrations; Cargo also needs to notice new files.
    println!("cargo:rerun-if-changed=../prism3d/migrations");
}
