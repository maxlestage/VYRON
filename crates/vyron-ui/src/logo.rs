//! The logo of VYRON: a V in a hexagon, both in the colors of VYRON (cyan,
//! violet, pink), on a tile of night lit in violet at the top and in teal
//! at the bottom.
//!
//! One drawing, in a square of 128 units, used twice: painted by egui in the
//! window, and turned into pixels for the icon of the program. The same
//! drawing is `assets/logo/vyron.svg` in the repository.

use egui::{Color32, Mesh, Pos2, Rect, Shape, vec2};

/// The left arm of the V, a little lit.
const LEFT: [(f32, f32); 5] = [
    (40.0, 42.0),
    (55.0, 42.0),
    (64.0, 69.0),
    (64.0, 89.0),
    (58.0, 89.0),
];
/// The right arm of the V.
const RIGHT: [(f32, f32); 5] = [
    (64.0, 69.0),
    (73.0, 42.0),
    (88.0, 42.0),
    (70.0, 89.0),
    (64.0, 89.0),
];
/// The tile: its side and the radius of its corners.
const TILE: (f32, f32, f32) = (4.0, 124.0, 28.0);
/// The hexagon: the radius of the middle of its line, and half its width,
/// both measured to the corners.
const HEXAGON: (f32, f32) = (46.0, 3.2);
/// How far the light of the hexagon goes, on each side of its line.
const GLOW: f32 = 9.0;
/// `cos 30°`.
const COS30: f32 = 0.866_025_4;

const CYAN: [f32; 3] = [124.0, 248.0, 255.0];
const VIOLET: [f32; 3] = [139.0, 92.0, 255.0];
const PINK: [f32; 3] = [255.0, 79.0, 216.0];
const NIGHT: [f32; 3] = [8.0, 9.0, 17.0];
const NIGHT_VIOLET: [f32; 3] = [66.0, 42.0, 128.0];
const NIGHT_TEAL: [f32; 3] = [30.0, 78.0, 74.0];

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The colors of VYRON along the diagonal, from `t = 0` (cyan) to `t = 1`
/// (pink).
fn stops(t: f32) -> [f32; 3] {
    if t < 0.5 {
        lerp3(CYAN, VIOLET, t * 2.0)
    } else {
        lerp3(VIOLET, PINK, (t - 0.5) * 2.0)
    }
}

/// The color of the hexagon at a point: cyan at the top left, pink at the
/// bottom right.
fn ring_color(x: f32, y: f32) -> [f32; 3] {
    stops(((x - 18.0) + (y - 18.0)) / 184.0)
}

/// The color of the V at a point: lighter than the hexagon, from lilac-cyan
/// to pink.
fn v_color(x: f32, y: f32) -> [f32; 3] {
    let t = ((x - 40.0) * 0.6 + (y - 42.0)) / (48.0 * 0.6 + 47.0);
    lerp3(stops(0.15 + t * 0.85), [255.0; 3], 0.08)
}

/// The left arm is lit: its color with a little more white.
fn lit(c: [f32; 3]) -> [f32; 3] {
    lerp3(c, [255.0; 3], 0.12)
}

/// The background of the tile at a point: the night, lit in violet at the
/// top left and in teal at the bottom right.
fn night(x: f32, y: f32) -> [f32; 3] {
    let violet = (1.0 - ((x - 30.0).hypot(y - 22.0) / 86.0)).max(0.0);
    let teal = (1.0 - ((x - 112.0).hypot(y - 114.0) / 70.0)).max(0.0);
    let c = lerp3(NIGHT, NIGHT_VIOLET, violet * violet * 0.9);
    lerp3(c, NIGHT_TEAL, teal * teal * 0.8)
}

/// How far a point is from the center, measured like the hexagon: its
/// corners, at the top and the bottom, are at the radius.
fn hex_radius(x: f32, y: f32) -> f32 {
    let px = (x - 64.0).abs();
    let py = (y - 64.0).abs();
    px.max(px * 0.5 + py * COS30) / COS30
}

/// The corners of the hexagon of radius `r`, from the top, clockwise.
fn hex_corners(r: f32) -> [(f32, f32); 6] {
    std::array::from_fn(|k| {
        let a = (-90.0 + 60.0 * k as f32).to_radians();
        (64.0 + r * a.cos(), 64.0 + r * a.sin())
    })
}

fn color32(c: [f32; 3], alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c[0].round() as u8,
        c[1].round() as u8,
        c[2].round() as u8,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// The outline of the tile, scaled by `s` around the center.
fn tile_outline(s: f32) -> Vec<(f32, f32)> {
    let (a, b, radius) = TILE;
    let corners = [
        (b - radius, a + radius, -90.0),
        (b - radius, b - radius, 0.0),
        (a + radius, b - radius, 90.0),
        (a + radius, a + radius, 180.0),
    ];
    let mut out = Vec::with_capacity(4 * 9);
    for (cx, cy, start) in corners {
        for i in 0..=8 {
            let angle = (start + i as f32 * 90.0 / 8.0_f32).to_radians();
            let x = cx + radius * angle.cos();
            let y = cy + radius * angle.sin();
            out.push((64.0 + (x - 64.0) * s, 64.0 + (y - 64.0) * s));
        }
    }
    out
}

/// A band between two closed outlines of the same number of points, each
/// point with its color.
fn band(mesh: &mut Mesh, outer: &[(Pos2, Color32)], inner: &[(Pos2, Color32)]) {
    let start = mesh.vertices.len() as u32;
    let n = outer.len() as u32;
    for &(p, c) in outer.iter().chain(inner) {
        mesh.colored_vertex(p, c);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(start + i, start + j, start + n + i);
        mesh.add_triangle(start + j, start + n + j, start + n + i);
    }
}

/// Paints the logo in `rect` (a square). With `tile`, on its tile of night;
/// without, the mark alone, for a dark background of the interface.
pub fn paint(painter: &egui::Painter, rect: Rect, tile: bool) {
    let scale = rect.width().min(rect.height()) / 128.0;
    let origin = rect.center() - vec2(64.0, 64.0) * scale;
    let at = |(x, y): (f32, f32)| origin + vec2(x, y) * scale;
    let mut mesh = Mesh::default();
    if tile {
        // Rings from the edge of the tile to its center, each point with
        // the color of the night there.
        const RINGS: usize = 14;
        let rings: Vec<Vec<(Pos2, Color32)>> = (0..=RINGS)
            .map(|k| {
                let s = 1.0 - k as f32 / RINGS as f32;
                tile_outline(s.max(0.001))
                    .into_iter()
                    .map(|(x, y)| (at((x, y)), color32(night(x, y), 1.0)))
                    .collect()
            })
            .collect();
        for pair in rings.windows(2) {
            band(&mut mesh, &pair[0], &pair[1]);
        }
    }
    // The hexagon: its light, then its line, each side cut in four so that
    // its colors follow the gradient.
    let (r, half) = HEXAGON;
    let outline = |radius: f32, alpha: f32, glow: bool| -> Vec<(Pos2, Color32)> {
        let corners = hex_corners(radius);
        let mut out = Vec::with_capacity(24);
        for k in 0..6 {
            let (x0, y0) = corners[k];
            let (x1, y1) = corners[(k + 1) % 6];
            for i in 0..4 {
                let t = i as f32 / 4.0;
                let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                let c = if glow { VIOLET } else { ring_color(x, y) };
                out.push((at((x, y)), color32(c, alpha)));
            }
        }
        out
    };
    let glow = 0.4;
    band(
        &mut mesh,
        &outline(r + half + GLOW, 0.0, true),
        &outline(r + half, glow, true),
    );
    band(
        &mut mesh,
        &outline(r - half, glow, true),
        &outline(r - half - GLOW, 0.0, true),
    );
    band(
        &mut mesh,
        &outline(r + half, 1.0, false),
        &outline(r - half, 1.0, false),
    );
    // The V.
    for (arm, light) in [(&LEFT, true), (&RIGHT, false)] {
        let start = mesh.vertices.len() as u32;
        for &(x, y) in arm {
            let c = v_color(x, y);
            mesh.colored_vertex(at((x, y)), color32(if light { lit(c) } else { c }, 1.0));
        }
        for i in 1..arm.len() as u32 - 1 {
            mesh.add_triangle(start, start + i, start + i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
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

fn in_tile(x: f32, y: f32) -> bool {
    let (a, b, radius) = TILE;
    let c = (a + b) / 2.0;
    let half = (b - a) / 2.0 - radius;
    let qx = ((x - c).abs() - half).max(0.0);
    let qy = ((y - c).abs() - half).max(0.0);
    qx.hypot(qy) <= radius
}

/// The color of the logo at a point of the 128 square, if any.
fn sample(x: f32, y: f32) -> Option<[f32; 3]> {
    if !in_tile(x, y) {
        return None;
    }
    if inside(&LEFT, x, y) {
        return Some(lit(v_color(x, y)));
    }
    if inside(&RIGHT, x, y) {
        return Some(v_color(x, y));
    }
    let (r, half) = HEXAGON;
    let d = (hex_radius(x, y) - r).abs();
    if d <= half {
        return Some(ring_color(x, y));
    }
    let glow = (1.0 - (d - half) / GLOW).max(0.0) * 0.4;
    Some(lerp3(night(x, y), VIOLET, glow))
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
    fn the_pixels_have_the_tile_the_hexagon_and_the_v() {
        let size = 128;
        let px = rgba(size);
        assert_eq!(px.len(), (size * size * 4) as usize);
        let at = |x: u32, y: u32| {
            let i = ((y * size + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        assert_eq!(at(0, 0)[3], 0, "the corners are transparent");
        assert_eq!(at(64, 6)[3], 255, "the tile is opaque");
        let top = at(64, 19);
        assert!(top[2] > 200, "the top of the hexagon is light: {top:?}");
        let bottom = at(64, 109);
        assert!(
            bottom[0] > 180,
            "the bottom of the hexagon is pink: {bottom:?}"
        );
        let v = at(47, 46);
        assert!(v[2] > 200, "the V is there: {v:?}");
        let middle = at(64, 50);
        assert!(middle[0] < 90, "the night is between the arms: {middle:?}");
    }
}
