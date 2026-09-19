fn main() {
    // The application bundle (icons, Worker package and helper resources) is
    // assembled by the fixed Application Build Plan (`bun run prisena:build`),
    // not by Tauri's bundler; this build script only generates the context.
    tauri_build::build()
}
