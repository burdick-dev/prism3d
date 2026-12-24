fn main() {
    // Cargo also needs to notice new SQLx migration files.
    println!("cargo:rerun-if-changed=migrations");
}
