//! The icon of VYRON, drawn by the program: a diamond of light on the night.

/// The icon's pixels, RGBA, `size` × `size`.
pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let radius = s * 0.22; // Corners of the tile.
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // The rounded tile: distance outside of it, in pixels.
            let qx = (px - s / 2.0).abs() - (s / 2.0 - radius);
            let qy = (py - s / 2.0).abs() - (s / 2.0 - radius);
            let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let tile = (0.5 - outside).clamp(0.0, 1.0);
            // The night: from #11131f at the top to #0b0d16 at the bottom.
            let t = py / s;
            let mut rgb = [
                lerp(17.0, 11.0, t),
                lerp(19.0, 13.0, t),
                lerp(31.0, 22.0, t),
            ];
            // The diamond: violet #8b7cff to cyan #7cf8ff, from left to right.
            let (dx, dy) = ((px - s / 2.0) / (s * 0.30), (py - s / 2.0) / (s * 0.36));
            let d = dx.abs() + dy.abs();
            let edge = ((1.0 - d) * s * 0.30).clamp(0.0, 1.0);
            let glow = ((1.25 - d) / 0.25).clamp(0.0, 1.0) * 0.25;
            let u = (px / s).clamp(0.0, 1.0);
            let light = [lerp(139.0, 124.0, u), lerp(124.0, 248.0, u), 255.0];
            for i in 0..3 {
                rgb[i] = lerp(rgb[i], light[i], (edge + glow).min(1.0));
            }
            out.extend([
                rgb[0] as u8,
                rgb[1] as u8,
                rgb[2] as u8,
                (tile * 255.0) as u8,
            ]);
        }
    }
    out
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The icon, for the window.
pub fn icon() -> eframe::egui::IconData {
    let size = 128;
    eframe::egui::IconData {
        rgba: rgba(size),
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_tile_with_a_diamond() {
        let size = 64;
        let px = rgba(size);
        assert_eq!(px.len(), (size * size * 4) as usize);
        let at = |x: u32, y: u32| &px[((y * size + x) * 4) as usize..][..4];
        assert_eq!(at(0, 0)[3], 0, "the corner is transparent");
        assert_eq!(at(32, 32)[3], 255, "the middle is opaque");
        assert!(at(32, 32)[2] > 200, "the middle is the diamond");
        assert!(at(32, 4)[2] < 80, "above it is the night");
    }
}
