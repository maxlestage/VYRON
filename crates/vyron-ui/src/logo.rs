//! The logo of VYRON: a faceted V in the colors of VYRON, followed by the
//! caret of an editor, on a tile of night.
//!
//! One drawing, in a square of 128 units, used twice: painted by egui in the
//! window, and turned into pixels for the icon of the program. The same
//! drawing is `assets/logo/vyron.svg` in the repository.

use egui::{Color32, Mesh, Rect, Shape, Stroke, vec2};

/// The left blade of the V, lit.
const LEFT: [(f32, f32); 5] = [
    (18.0, 30.0),
    (42.0, 30.0),
    (60.0, 80.0),
    (60.0, 100.0),
    (49.0, 100.0),
];
/// The right blade of the V.
const RIGHT: [(f32, f32); 5] = [
    (60.0, 80.0),
    (78.0, 30.0),
    (102.0, 30.0),
    (71.0, 100.0),
    (60.0, 100.0),
];
/// The caret: left, top, right, bottom.
const CARET: [f32; 4] = [96.0, 70.0, 106.0, 100.0];
/// The tile: its side and the radius of its corners.
const TILE: (f32, f32, f32) = (4.0, 124.0, 28.0);

const CYAN: [f32; 3] = [124.0, 248.0, 255.0];
const VIOLET: [f32; 3] = [139.0, 108.0, 255.0];
const PINK: [f32; 3] = [255.0, 79.0, 216.0];
const NIGHT_TOP: [f32; 3] = [29.0, 32.0, 64.0];
const NIGHT_BOTTOM: [f32; 3] = [9.0, 10.0, 19.0];

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The color of the V at a point: cyan at the top left, violet, then pink
/// at the bottom right.
fn gradient(x: f32, y: f32) -> [f32; 3] {
    let u = (x - 18.0) / 84.0;
    let v = (y - 30.0) / 70.0;
    let t = ((u - 0.1) * 0.8 + v) / 1.64;
    if t < 0.5 {
        lerp3(CYAN, VIOLET, t * 2.0)
    } else {
        lerp3(VIOLET, PINK, (t - 0.5) * 2.0)
    }
}

/// The left blade is lit: its color with a fifth of white.
fn lit(c: [f32; 3]) -> [f32; 3] {
    lerp3(c, [255.0; 3], 0.2)
}

/// The background of the tile at a point: the night, lit in violet near the
/// top of the V.
fn night(x: f32, y: f32) -> [f32; 3] {
    let base = lerp3(NIGHT_TOP, NIGHT_BOTTOM, (x + y - 8.0) / 240.0);
    let d = ((x - 64.0).powi(2) + (y - 46.0).powi(2)).sqrt() / 72.0;
    lerp3(base, VIOLET, (1.0 - d).max(0.0) * 0.35)
}

fn color32(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)
}

/// Paints the logo in `rect` (a square). With `tile`, on its tile of night;
/// without, the mark alone, for a dark background of the interface.
pub fn paint(painter: &egui::Painter, rect: Rect, tile: bool) {
    let scale = rect.width().min(rect.height()) / 128.0;
    let origin = rect.center() - vec2(64.0, 64.0) * scale;
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    if tile {
        let (a, b, radius) = TILE;
        let tile = Rect::from_min_max(at(a, a), at(b, b));
        painter.rect_filled(tile, radius * scale, color32(night(64.0, 64.0)));
        // The light behind the V, and the edge of the tile.
        let glow = Rect::from_center_size(at(64.0, 50.0), vec2(84.0, 70.0) * scale);
        painter.rect_filled(
            glow,
            30.0 * scale,
            Color32::from_rgba_unmultiplied(139, 108, 255, 26),
        );
        painter.rect_stroke(
            tile,
            radius * scale,
            Stroke::new((scale).max(0.5), Color32::from_white_alpha(22)),
            egui::StrokeKind::Inside,
        );
    }
    for (blade, light) in [(&LEFT, true), (&RIGHT, false)] {
        let mut mesh = Mesh::default();
        for &(x, y) in blade {
            let c = gradient(x, y);
            mesh.colored_vertex(at(x, y), color32(if light { lit(c) } else { c }));
        }
        for i in 1..blade.len() as u32 - 1 {
            mesh.add_triangle(0, i, i + 1);
        }
        painter.add(Shape::mesh(mesh));
    }
    let [l, t, r, b] = CARET;
    painter.rect_filled(
        Rect::from_min_max(at(l, t), at(r, b)),
        2.5 * scale,
        color32(CYAN),
    );
}

fn inside(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut odd = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn in_rounded(x: f32, y: f32, min: f32, max: f32, radius: f32) -> bool {
    let c = (min + max) / 2.0;
    let half = (max - min) / 2.0 - radius;
    let qx = ((x - c).abs() - half).max(0.0);
    let qy = ((y - c).abs() - half).max(0.0);
    qx.hypot(qy) <= radius
}

/// The color of the logo at a point of the 128 square, if any.
fn sample(x: f32, y: f32) -> Option<[f32; 3]> {
    let (a, b, radius) = TILE;
    if !in_rounded(x, y, a, b, radius) {
        return None;
    }
    let [l, t, r, bottom] = CARET;
    if (l..r).contains(&x) && (t..bottom).contains(&y) && in_rounded_rect(x, y, CARET, 2.5) {
        return Some(CYAN);
    }
    if inside(&LEFT, x, y) {
        return Some(lit(gradient(x, y)));
    }
    if inside(&RIGHT, x, y) {
        return Some(gradient(x, y));
    }
    Some(night(x, y))
}

fn in_rounded_rect(x: f32, y: f32, [l, t, r, b]: [f32; 4], radius: f32) -> bool {
    let cx = (l + r) / 2.0;
    let cy = (t + b) / 2.0;
    let qx = ((x - cx).abs() - ((r - l) / 2.0 - radius)).max(0.0);
    let qy = ((y - cy).abs() - ((b - t) / 2.0 - radius)).max(0.0);
    qx.hypot(qy) <= radius
}

/// The logo as pixels, RGBA, `size` × `size`, smoothed with 4 × 4 samples
/// per pixel.
pub fn rgba(size: u32) -> Vec<u8> {
    const N: u32 = 4;
    let unit = 128.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut sum = [0.0f32; 3];
            let mut hits = 0u32;
            for sy in 0..N {
                for sx in 0..N {
                    let x = (px as f32 + (sx as f32 + 0.5) / N as f32) * unit;
                    let y = (py as f32 + (sy as f32 + 0.5) / N as f32) * unit;
                    if let Some(c) = sample(x, y) {
                        for i in 0..3 {
                            sum[i] += c[i];
                        }
                        hits += 1;
                    }
                }
            }
            if hits == 0 {
                out.extend([0, 0, 0, 0]);
            } else {
                let n = hits as f32;
                out.extend([
                    (sum[0] / n).round() as u8,
                    (sum[1] / n).round() as u8,
                    (sum[2] / n).round() as u8,
                    (hits * 255 / (N * N)) as u8,
                ]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pixels_have_the_tile_the_v_and_the_caret() {
        let size = 64;
        let px = rgba(size);
        assert_eq!(px.len(), (size * size * 4) as usize);
        let at = |x: u32, y: u32| {
            let i = ((y * size + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        assert_eq!(at(0, 0)[3], 0, "the corners are transparent");
        assert_eq!(at(32, 4)[3], 255, "the tile is opaque");
        let caret = at(50, 44);
        assert!(
            caret[1] > 200 && caret[2] > 200,
            "the caret is cyan: {caret:?}"
        );
        let left = at(12, 18);
        assert!(left[2] > 200, "the top of the V is light: {left:?}");
        let pink = at(34, 48);
        assert!(pink[0] > 150, "the bottom of the V turns pink: {pink:?}");
    }
}
