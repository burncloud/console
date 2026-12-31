#![forbid(unsafe_code)]
mod catalog;
mod deployment;
mod download;
mod globe;
#[cfg(not(target_arch = "wasm32"))]
mod layout;
mod live;
mod market;
#[path = "../../node_release.rs"]
mod node_release;
mod operator;
#[cfg(not(target_arch = "wasm32"))]
mod site;
#[cfg(target_arch = "wasm32")]
use burncloud_console_web::client;
mod console;
#[cfg(target_arch = "wasm32")]
#[path = "../../src/network.rs"]
mod network;
mod public;
#[cfg(not(target_arch = "wasm32"))]
mod publish;
mod screen;
mod ui;
#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::io::Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::args_os().nth(1).map_or_else(
        || {
            root.join(if cfg!(feature = "preview") {
                "preview-dist"
            } else {
                "dist"
            })
        },
        std::path::PathBuf::from,
    );

    publish::generate(root, &out)?;
    Ok(())
}
#[cfg(target_arch = "wasm32")]
fn main() {
    ui::launch();
}
