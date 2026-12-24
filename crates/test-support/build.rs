fn main() {
    // sqlx::migrate! embeds migrations; Cargo also needs to notice new files.
    println!("cargo:rerun-if-changed=../../host/service/migrations");
    println!("cargo:rerun-if-changed=../../apps/printers/service/migrations");
}
