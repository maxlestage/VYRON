//! The icon of VYRON, for the window: the logo (a V in a hexagon), drawn by
//! the program.

/// The icon, for the window. On macOS it is also that of the Dock while
/// VYRON runs: there it follows the grid of Apple, as `vyron.icns` does.
pub fn icon() -> eframe::egui::IconData {
    let size = 256;
    let rgba = if cfg!(target_os = "macos") {
        vyron_ui::logo::mac_rgba(size)
    } else {
        vyron_ui::logo::rgba(size)
    };
    eframe::egui::IconData {
        rgba,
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

    /// The sizes of `assets/icons/vyron-<size>.png`, for the menus of Linux.
    const PNGS: [u32; 7] = [16, 32, 48, 64, 128, 256, 512];
    /// The sizes in `vyron.ico`, for Windows.
    const ICO: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    /// The images in `vyron.icns`, for macOS: their type and their size.
    const ICNS: [(&[u8; 4], u32); 10] = [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"icp6", 64),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic13", 256),
    ];

    /// The logo at `size` pixels, as a PNG.
    fn png(size: u32) -> Vec<u8> {
        encode(size, &vyron_ui::logo::rgba(size))
    }

    /// The logo of macOS (on the grid of Apple) at `size` pixels, as a PNG.
    fn mac_png(size: u32) -> Vec<u8> {
        encode(size, &vyron_ui::logo::mac_rgba(size))
    }

    /// Pixels in RGBA as a PNG.
    fn encode(size: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
        writer.finish().unwrap();
        out
    }

    /// An icon of Windows: a directory of images, each one a PNG.
    fn ico() -> Vec<u8> {
        let images: Vec<(u32, Vec<u8>)> = ICO.iter().map(|&size| (size, png(size))).collect();
        let mut out = vec![0, 0, 1, 0];
        out.extend((images.len() as u16).to_le_bytes());
        let mut offset = 6 + 16 * images.len() as u32;
        for (size, data) in &images {
            // 0 means 256.
            let side = if *size >= 256 { 0 } else { *size as u8 };
            out.extend([side, side, 0, 0]);
            out.extend(1u16.to_le_bytes());
            out.extend(32u16.to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(offset.to_le_bytes());
            offset += data.len() as u32;
        }
        for (_, data) in images {
            out.extend(data);
        }
        out
    }

    /// An icon of macOS: a list of typed images, each one a PNG.
    fn icns() -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, size) in ICNS {
            let data = mac_png(size);
            body.extend(kind);
            body.extend((data.len() as u32 + 8).to_be_bytes());
            body.extend(data);
        }
        let mut out = b"icns".to_vec();
        out.extend((body.len() as u32 + 8).to_be_bytes());
        out.extend(body);
        out
    }

    /// The pixels of a PNG, in RGBA.
    fn pixels(bytes: &[u8]) -> (u32, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        buf.truncate(info.buffer_size());
        (info.width, buf)
    }

    /// The PNGs inside an `.ico` or an `.icns`, in order.
    fn inside(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if bytes.starts_with(b"icns") {
            let mut at = 8;
            while at < bytes.len() {
                let len = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
                out.push(bytes[at + 8..at + len].to_vec());
                at += len;
            }
        } else {
            let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
            for i in 0..count {
                let entry = &bytes[6 + 16 * i..6 + 16 * (i + 1)];
                let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
                let at = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
                out.push(bytes[at..at + len].to_vec());
            }
        }
        out
    }

    /// The icons of the installers, in `assets/icons`, are the logo the
    /// program draws. `VYRON_WRITE_ICONS=1 cargo test -p vyron-app icons`
    /// writes them again after a change of the logo.
    #[test]
    fn the_icons_of_the_installers_are_the_logo() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        let mut files: Vec<(String, Vec<u8>)> = PNGS
            .iter()
            .map(|size| (format!("vyron-{size}.png"), png(*size)))
            .collect();
        files.push(("vyron.ico".into(), ico()));
        files.push(("vyron.icns".into(), icns()));
        if std::env::var_os("VYRON_WRITE_ICONS").is_some() {
            std::fs::create_dir_all(&dir).unwrap();
            for (name, bytes) in &files {
                std::fs::write(dir.join(name), bytes).unwrap();
            }
        }
        for (name, bytes) in files {
            let saved = std::fs::read(dir.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            // The pixels count, not the bytes: another version of the
            // encoder may compress them otherwise.
            let (want, got) = if name.ends_with(".png") {
                (vec![bytes], vec![saved])
            } else {
                (inside(&bytes), inside(&saved))
            };
            assert_eq!(want.len(), got.len(), "{name}");
            for (want, got) in want.iter().zip(&got) {
                assert!(pixels(want) == pixels(got), "{name} is not the logo");
            }
        }
    }
}
