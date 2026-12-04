//! The icon of VYRON, for the window: the logo (a V in a hexagon), drawn by
//! the program.

/// The icon, for the window.
pub fn icon() -> eframe::egui::IconData {
    let size = 256;
    eframe::egui::IconData {
        rgba: vyron_ui::logo::rgba(size),
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_the_logo() {
        let icon = icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        assert_eq!(icon.rgba[3], 0, "the corner is transparent");
    }
}
