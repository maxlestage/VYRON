//! Pictures read to be shown: a PNG measured from its header, and decoded
//! into the pixels a texture is made of.

/// The size of a PNG, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

/// A PNG decoded: its width, its height, and its pixels in RGBA, at most
/// `max` pixels wide and high.
pub fn decode_png(bytes: &[u8], max: u32) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = png_size(bytes)?;
    if w == 0 || h == 0 || w > max || h > max {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let pixels = (info.width * info.height) as usize;
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == pixels * 4).then_some((info.width, info.height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 × 1 PNG: one red pixel, one transparent.
    fn two_pixels() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut bytes, 2, 1);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
        }
        bytes
    }

    #[test]
    fn a_png_is_measured_and_decoded() {
        let bytes = two_pixels();
        assert_eq!(png_size(&bytes), Some((2, 1)));
        let (w, h, rgba) = decode_png(&bytes, 4096).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, [255, 0, 0, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn what_is_too_big_or_no_png_is_refused() {
        let bytes = two_pixels();
        // Wider than what is asked for at most.
        assert_eq!(decode_png(&bytes, 1), None);
        assert_eq!(
            png_size(b"GIF89a, not a PNG at all, whatever it says"),
            None
        );
        assert_eq!(decode_png(b"", 4096), None);
        // A header alone: a size, and nothing to decode.
        assert_eq!(png_size(&bytes[..24]), Some((2, 1)));
        assert_eq!(decode_png(&bytes[..24], 4096), None);
    }
}
