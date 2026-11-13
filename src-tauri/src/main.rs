#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Source-only CLI branches before App/window/credential/Source startup.
    if prisena_lib::run_native_reader_ui_source_tool_if_requested() {
        return;
    }
    prisena_lib::run();
}
