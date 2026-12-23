//! The problems the servers found: from one to the next, and their list.

use super::*;

impl Workbench {
    /// Goes to the next problem of the active document (or the previous).
    pub(crate) fn lsp_next_problem(&mut self, forward: bool) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        let caret = doc.buffer.selection().head;
        let marks: Vec<usize> = doc
            .view
            .marks
            .iter()
            .filter(|m| m.severity <= Severity::Warning)
            .map(|m| m.range.start)
            .collect();
        if marks.is_empty() {
            let t = self.strings();
            self.say(Level::Info, t.lsp_no_problem_here.to_owned());
            return;
        }
        let target = if forward {
            marks
                .iter()
                .copied()
                .find(|&m| m > caret)
                .unwrap_or(marks[0])
        } else {
            marks
                .iter()
                .copied()
                .rev()
                .find(|&m| m < caret)
                .or_else(|| marks.last().copied())
                .unwrap_or(caret)
        };
        let doc = &mut self.docs[index];
        doc.buffer.set_caret(target, false);
        doc.view.scroll_to_caret = true;
        self.language.lsp.pending_card = true;
    }
}

/// The problems of the files, in the bottom panel.
pub(crate) fn problems_view(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let top = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
    let mut files: Vec<(&PathBuf, &Vec<Diagnostic>)> = wb.language.lsp.diagnostics.iter().collect();
    files.sort_by_key(|(p, list)| {
        (
            list.iter()
                .map(|d| d.severity)
                .min()
                .unwrap_or(Severity::Hint),
            (*p).clone(),
        )
    });
    let mut go = None;
    let mut fix_it = false;
    let settings_problems = wb.problems().to_vec();
    if files.is_empty() && settings_problems.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icons::PASS).color(colors.success));
            ui.label(RichText::new(t.no_problems).color(colors.success));
        });
        ui.label(
            RichText::new(t.lsp_problems_help)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    }
    ScrollArea::vertical()
        .id_salt("vyron-problems")
        .auto_shrink(false)
        .show(ui, |ui| {
            for p in &settings_problems {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(icons::WARNING).color(colors.warning));
                    ui.label(RichText::new(p).color(colors.text));
                });
            }
            for (path, list) in files {
                let shown = top
                    .as_ref()
                    .and_then(|r| path.strip_prefix(r).ok())
                    .unwrap_or(path);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{}  {}  ({})",
                        icons::NEW_FILE,
                        shown.display(),
                        list.len()
                    ))
                    .size(12.0)
                    .strong()
                    .color(colors.text_muted),
                );
                let mut sorted: Vec<&Diagnostic> = list.iter().collect();
                sorted.sort_by_key(|d| (d.severity, d.range.start));
                for d in sorted {
                    let first = d.message.lines().next().unwrap_or_default();
                    let mut text = format!("{}  {first}", severity_icon(d.severity));
                    if let Some(src) = &d.source {
                        text.push_str(&format!("   {src}"));
                    }
                    let place = format!(
                        "  [{}:{}]",
                        d.range.start.line + 1,
                        d.range.start.character + 1
                    );
                    ui.horizontal(|ui| {
                        // The assistant fixes it: the file opens there first.
                        let fix = crate::chrome::icon_button(
                            ui,
                            icons::SPARKLE,
                            t.command(vyron_core::CommandId::FixWithAssistant),
                            20.0,
                            false,
                            colors,
                        );
                        if fix.clicked() {
                            go = Some((path.clone(), d.range.start));
                            fix_it = true;
                        }
                        let r = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(text + &place)
                                        .size(12.5)
                                        .color(severity_color(d.severity, colors)),
                                )
                                .frame(false),
                            )
                            .on_hover_text(&d.message);
                        if r.clicked() {
                            go = Some((path.clone(), d.range.start));
                        }
                    });
                }
            }
        });
    if let Some((path, p)) = go {
        let enc = wb
            .language
            .lsp
            .by_path
            .get(&path)
            .and_then(|&s| wb.language.lsp.servers.get(s))
            .map(Server::encoding)
            .unwrap_or_default();
        wb.lsp_open_location(&path, p, enc);
        if fix_it {
            wb.fix_with_assistant();
        }
    }
}

/// The bottom panel shows the problems.
pub(crate) fn show_problems(wb: &mut Workbench) {
    wb.layout.bottom = BottomView::Problems;
    if !wb.settings().layout.bottom_panel {
        wb.queue.push(vyron_core::CommandId::ToggleBottomPanel);
    }
}
