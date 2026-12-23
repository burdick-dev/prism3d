fn main() {
    // SQLx embeds migrations; a new migration must rebuild the service.
    println!("cargo:rerun-if-changed=migrations");
}
