//! Faces without a window: see `src/faces/cli.rs`. An example and not a second
//! program of the app, because Tauri would put that into the installer. On Windows
//! it starts after `scripts/faces-index-manifest.py`.
fn main() {
    std::process::exit(foxcull_codex_lib::faces::cli::main());
}
