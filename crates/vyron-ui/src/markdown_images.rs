//! Pictures in Markdown: one pasted is saved beside the document, in its
//! `images` folder, and a link to it is written; pictures dropped on the
//! document are linked where they are.

use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use vyron_core::Language;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{reached_from, relative};
use vyron_filesystem::Door;

/// The folder, beside the document, where pasted pictures go.
pub const FOLDER: &str = "images";

/// The link to a picture: `![alt](path)`, the path between `<` and `>`
/// when it holds spaces or brackets.
pub fn link(alt: &str, path: &str) -> String {
    if path.contains([' ', '(', ')']) {
        format!("![{alt}](<{path}>)")
    } else {
        format!("![{alt}]({path})")
    }
}

/// A file name for a picture of a document that is not yet in the folder:
/// `notes-1.png`, `notes-2.png`… `taken` says that one that is not on the
/// disk is not free all the same.
pub fn free_name(folder: &Path, document: &Path, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let stem: String = document
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_owned())
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    (1..)
        .map(|n| folder.join(format!("{stem}-{n}.png")))
        .find(|p| !p.exists() && !taken(p))
        .unwrap_or_else(|| folder.join(format!("{stem}.png")))
}

/// Writes a picture as PNG, in a file of its own.
fn save_png(door: &mut Door, image: &egui::ColorImage, path: &Path) -> Result<(), String> {
    let [w, h] = image.resolution();
    let bytes: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let picture = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
        .ok_or_else(|| "bad size".to_owned())?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    door.create(path, png.get_ref()).map_err(|e| e.to_string())
}

impl Workbench {
    /// The Markdown document shown, with its folder.
    fn markdown_folder(&self) -> Option<(usize, PathBuf)> {
        let i = self.active?;
        let d = &self.docs[i];
        if d.language != Language::Markdown {
            return None;
        }
        Some((i, d.path.as_deref()?.parent()?.to_path_buf()))
    }

    /// Pictures dropped while a Markdown document is shown: a link to each
    /// is written at the caret. The other files are given back, to open.
    pub(crate) fn markdown_drop(&mut self, dropped: Vec<PathBuf>) -> Vec<PathBuf> {
        if dropped.is_empty() || !dropped.iter().all(|p| crate::image_view::is_image(p)) {
            return dropped;
        }
        let Some((i, folder)) = self.markdown_folder() else {
            return dropped;
        };
        let links: Vec<String> = dropped
            .iter()
            .map(|p| {
                let alt = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                // Beside the document, whatever way its folder was written.
                link(&alt, &relative(&folder, &reached_from(&folder, p)))
            })
            .collect();
        let b = &mut self.docs[i].buffer;
        b.insert(&links.join("\n"));
        self.docs[i].view.scroll_to_caret = true;
        self.focus_editor = true;
        Vec::new()
    }

    /// Saves the pictures pasted into the Markdown document shown, in the
    /// `images` folder beside it, and writes a link to each.
    pub(crate) fn markdown_pasted_images(&mut self) {
        let Some(i) = self.active else {
            return;
        };
        if self
            .docs
            .get(i)
            .is_none_or(|d| d.view.pasted_images.is_empty())
        {
            return;
        }
        let images = std::mem::take(&mut self.docs[i].view.pasted_images);
        let t = self.strings();
        let Some((_, folder)) = self.markdown_folder() else {
            self.say(Level::Warn, t.md_image_untitled.to_owned());
            return;
        };
        // No name is free there: the picture can be pasted again.
        let why = self.online_no_folder(&folder.join(FOLDER));
        if self.online_says_no(why) {
            return;
        }
        let document = self.docs[i].path.clone().unwrap_or_default();
        for image in images {
            let online = |path: &Path| self.online_has(path);
            let path = free_name(&folder.join(FOLDER), &document, &online);
            let saved = self.tool_door(&path).and_then(|mut door| {
                let saved = save_png(&mut door, &image, &path);
                self.files_changed(door.close());
                saved
            });
            if let Err(e) = saved {
                self.say(Level::Error, fill(t.md_image_error, &[&t.plain(&e)]));
                return;
            }
            let rel = relative(&folder, &path);
            let b = &mut self.docs[i].buffer;
            let alt = b.selected_text();
            b.insert(&link(alt.trim(), &rel));
            self.docs[i].view.scroll_to_caret = true;
            self.say(Level::Info, fill(t.md_image_saved, &[&rel]));
        }
        if let Some(tree) = &mut self.explorer.tree {
            let read = tree.reveal(&folder.join(FOLDER));
            self.read_dirs(read);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_filesystem::By;

    #[test]
    fn paths_from_the_document() {
        let base = Path::new("/home/nora/notes");
        assert_eq!(
            relative(base, Path::new("/home/nora/notes/images/a.png")),
            "images/a.png"
        );
        assert_eq!(
            relative(base, Path::new("/home/nora/pics/b c.png")),
            "../pics/b c.png"
        );
        assert_eq!(link("", "images/a.png"), "![](images/a.png)");
        assert_eq!(
            link("Logo", "../pics/b c.png"),
            "![Logo](<../pics/b c.png>)"
        );
    }

    #[test]
    fn a_pasted_picture_is_saved_under_a_free_name() {
        let dir = std::env::temp_dir().join(format!("vyron-md-img-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let doc = dir.join("My notes.md");
        let first = free_name(&dir.join(FOLDER), &doc, &|_| false);
        assert_eq!(first, dir.join("images/My-notes-1.png"));
        let image = egui::ColorImage::new([3, 2], vec![egui::Color32::RED; 6]);
        std::fs::create_dir_all(&dir).unwrap();
        let mut door = Door::of_project(&dir, By::Tool, None);
        save_png(&mut door, &image, &first).unwrap();
        // One there already is not written over.
        assert!(save_png(&mut door, &image, &first).is_err());
        assert_eq!(door.close().files.len(), 1);
        let back = image::open(&first).unwrap().into_rgba8();
        assert_eq!(back.dimensions(), (3, 2));
        assert_eq!(back.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(
            free_name(&dir.join(FOLDER), &doc, &|_| false),
            dir.join("images/My-notes-2.png")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
