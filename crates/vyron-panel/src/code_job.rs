//! Code laid out in the colors of its language, for the panels that show
//! some.

use crate::look::Palette;
use egui::FontId;
use egui::text::{LayoutJob, TextFormat};
use vyron_highlight::{self as highlight, State};

/// A text of code laid out in the colors of its language.
pub fn code_job(
    text: &str,
    lang: Option<vyron_core::Language>,
    size: f32,
    colors: &Palette,
) -> LayoutJob {
    let font = FontId::monospace(size);
    let mut job = LayoutJob::default();
    let mut state = State::NORMAL;
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            job.append("\n", 0.0, TextFormat::simple(font.clone(), colors.text));
        }
        let spans = match lang {
            Some(lang) => {
                let (spans, next) = highlight::spans(line, lang, state);
                state = next;
                spans
            }
            None => Vec::new(),
        };
        let chars: Vec<char> = line.chars().collect();
        let mut at = 0;
        let piece = |job: &mut LayoutJob, from: usize, to: usize, color| {
            if from < to {
                let s: String = chars[from..to].iter().collect();
                job.append(&s, 0.0, TextFormat::simple(font.clone(), color));
            }
        };
        for span in &spans {
            let start = span.start.min(chars.len());
            let end = span.end.min(chars.len());
            if start < at {
                continue;
            }
            piece(&mut job, at, start, colors.text);
            piece(&mut job, start, end, colors.syntax(span.kind));
            at = end;
        }
        piece(&mut job, at, chars.len(), colors.text);
    }
    job
}
