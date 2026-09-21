fn main() {
    // The application bundle (icons, Worker package and helper resources) is
    // assembled by the Application Build Plan (`bun run prisena:build`),
    // not by Tauri's bundler. Codegen caches icon bytes, so explicitly track
    // their generated inputs to refresh the context after an artwork change.
    println!("cargo:rerun-if-changed=icons/AppIcon.icns");
    println!("cargo:rerun-if-changed=icons/AppIcon.png");
    tauri_build::build()
}
