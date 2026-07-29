fn main() {
    // Tauri's context macro requires a PNG even when bundling is disabled.
    // Keep the throwaway prototype self-contained by materializing a tiny
    // RGBA development icon before code generation.
    const ICON: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 80, 208, 177, 250,
        15, 0, 2, 124, 1, 134, 110, 214, 86, 86, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let icon_dir = std::path::Path::new("icons");
    let icon_path = icon_dir.join("icon.png");
    let icon_is_current = std::fs::read(&icon_path)
        .map(|existing| existing == ICON)
        .unwrap_or(false);
    if !icon_is_current {
        std::fs::create_dir_all(icon_dir).expect("create prototype icon directory");
        std::fs::write(icon_path, ICON).expect("write prototype icon");
    }
    tauri_build::build()
}
