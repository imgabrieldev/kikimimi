use std::path::Path;

fn main() {
    let page = Path::new("../../page/dist/page.js");
    println!("cargo:rerun-if-changed={}", page.display());
    assert!(page.exists(), "the script for Meet's page is not built: run `npm ci && npm run build` in page/");
    // Naming the commands here makes each one refused to every web view that no capability file gives it to.
    let commands = tauri_build::AppManifest::new().commands(&["feed_event", "feed_piece", "feed_portrait", "ui"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)).expect("tauri's build script");
}
