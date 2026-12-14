//! What the program is built with.

/// The window opens web addresses (a bug report on GitHub, the links of
/// the Markdown preview, of the terminal, of the assistant): without the
/// `links` feature of eframe, egui only writes "Cannot open url" in the
/// log and nothing opens.
#[test]
fn the_window_can_open_web_addresses() {
    let manifest = include_str!("../../../Cargo.toml");
    let eframe = manifest
        .lines()
        .find(|l| l.starts_with("eframe = "))
        .expect("eframe in the workspace");
    assert!(eframe.contains("\"links\""), "{eframe}");
}
