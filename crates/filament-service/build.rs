fn main() {
    // sqlx::migrate! embeds migrations; Cargo also needs to notice new files.
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=migration-history/0032_filament_places.sql");
}
