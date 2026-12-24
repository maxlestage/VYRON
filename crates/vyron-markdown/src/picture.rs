//! The pictures a document shows, read from the disk.

use std::path::Path;
use vyron_core::Strings;

/// The largest file shown, in bytes.
const LARGEST: u64 = 256 * 1024 * 1024;

/// A picture read from the disk.
pub struct Decoded {
    /// Its size in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its pixels, four bytes each, row after row.
    rgba: Vec<u8>,
    /// Its pixels as shown: smaller when the picture is larger than a
    /// texture can be.
    shown: (usize, usize, Vec<u8>),
    /// The format, in capitals.
    pub format: String,
    /// The size of the file.
    pub bytes: u64,
}

impl Decoded {
    /// The pixels to put in a texture: the picture made smaller when it is
    /// larger than a texture can be.
    pub fn texture_image(&self) -> egui::ColorImage {
        let (w, h, small) = &self.shown;
        if small.is_empty() {
            egui::ColorImage::from_rgba_unmultiplied(
                [self.width as usize, self.height as usize],
                &self.rgba,
            )
        } else {
            egui::ColorImage::from_rgba_unmultiplied([*w, *h], small)
        }
    }

    /// The color of a pixel.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba.get(i..i + 4).map(|p| [p[0], p[1], p[2], p[3]])
    }
}

/// Reads a picture; `largest` is the largest side a texture can have. In
/// place of one too heavy, its size, in the language of the person.
pub fn decode(path: &Path, largest: usize, t: &Strings) -> Result<Decoded, String> {
    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if bytes > LARGEST {
        return Err(t.size(bytes));
    }
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let format = reader
        .format()
        .map(|f| format!("{f:?}").to_uppercase())
        .unwrap_or_default();
    let picture = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    let (width, height) = picture.dimensions();
    let shown = if width as usize > largest || height as usize > largest {
        let k = largest as f32 / width.max(height) as f32;
        let (w, h) = (
            ((width as f32 * k) as u32).max(1),
            ((height as f32 * k) as u32).max(1),
        );
        let small = image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle);
        (w as usize, h as usize, small.into_raw())
    } else {
        (width as usize, height as usize, Vec::new())
    };
    Ok(Decoded {
        width,
        height,
        rgba: picture.into_raw(),
        shown,
        format,
        bytes,
    })
}
