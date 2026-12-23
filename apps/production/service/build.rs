fn main() {
    // SQLx embeds the baseline; creating a new file must trigger recompilation.
    println!("cargo:rerun-if-changed=migrations");
}
