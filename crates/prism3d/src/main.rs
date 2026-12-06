fn main() {
    // The server is the only process that will own printer connections.
    // Filament is linked here so this binary carries that crate.
    let _library = filament::LIBRARY_NAME;
}
