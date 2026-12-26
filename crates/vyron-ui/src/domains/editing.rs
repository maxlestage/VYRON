//! Editing the text of the document in front: carets, lines and
//! paragraphs, comments, brackets, sorting, case, columns, folding.

use crate::workbench::Workbench;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;

/// What editing the text keeps.
#[derive(Default)]
pub struct Editing {
    /// The last copies made in VYRON, in memory only.
    pub clipboard: crate::clipboard::History,
    /// The snippets of the user and of the project, read again now and then.
    pub(crate) snippets: crate::snippets::Cache,
    /// The words of the document shown, counted at a version of it.
    pub(crate) word_stats: Option<((DocumentId, TextVersion), crate::word_count::Stats)>,
    /// JSON checked and formatted without a server.
    pub(crate) json: crate::json_tools::JsonState,
    /// The links of Markdown checked without a server.
    pub(crate) md_links: crate::markdown_links::LinkCheck,
    /// The languages the spell checker was last set to.
    pub(crate) spell_langs: Vec<vyron_editor_view::spelling::Lang>,
}

impl Workbench {
    /// Runs a command that edits the document in front; false when it is
    /// not one.
    pub(crate) fn run_editing(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::SingleCaret => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.single();
                }
            }
            CommandId::ToggleComment => {
                if let Some(d) = self.active_document_mut()
                    && let Some(prefix) = d.language.line_comment()
                {
                    d.buffer.toggle_comment(prefix);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DuplicateLine => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.duplicate_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DuplicateSelection => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.duplicate_selection();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::MoveLineUp | CommandId::MoveLineDown => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.move_lines(command == CommandId::MoveLineUp);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::MoveParagraphUp | CommandId::MoveParagraphDown => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer
                        .swap_paragraph(command == CommandId::MoveParagraphUp);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DuplicateParagraph | CommandId::DeleteParagraph => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::DuplicateParagraph {
                        d.buffer.duplicate_paragraph();
                    } else {
                        d.buffer.delete_paragraph();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SortParagraphs
            | CommandId::SortParagraphsByLength
            | CommandId::ReverseParagraphs
            | CommandId::ShuffleParagraphs
            | CommandId::MergeParagraphs => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::SortParagraphs => d.buffer.sort_paragraphs(),
                        CommandId::SortParagraphsByLength => d.buffer.sort_paragraphs_by_length(),
                        CommandId::ReverseParagraphs => d.buffer.reverse_paragraphs(),
                        CommandId::ShuffleParagraphs => {
                            d.buffer.shuffle_paragraphs(crate::snippets::random())
                        }
                        _ => d.buffer.merge_paragraphs(),
                    };
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectParagraph => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_paragraph();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectLines => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DeleteLine => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.delete_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::CopyLineUp
            | CommandId::CopyLineDown
            | CommandId::InsertLineBelow
            | CommandId::InsertLineAbove
            | CommandId::TitleCase
            | CommandId::SentenceCase => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::CopyLineUp => d.buffer.copy_lines(true),
                        CommandId::CopyLineDown => d.buffer.copy_lines(false),
                        CommandId::InsertLineBelow => d.buffer.insert_line(false),
                        CommandId::InsertLineAbove => d.buffer.insert_line(true),
                        CommandId::SentenceCase => d.buffer.sentence_case(),
                        _ => d.buffer.title_case(),
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ToggleBlockComment => {
                if let Some(d) = self.active_document_mut()
                    && let Some((open, close)) = d.language.block_comment()
                {
                    d.buffer.toggle_block_comment(open, close);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::GoToBracket => {
                if let Some(d) = self.active_document_mut() {
                    let text: Vec<char> = d.buffer.text().chars().collect();
                    let caret = d.buffer.selection().head;
                    if let Some((here, there)) = crate::matching::matching_bracket(&text, caret) {
                        // Before an opening bracket, after a closing one:
                        // the caret lands on the other side of the pair.
                        let at = if there > here { there + 1 } else { there };
                        d.buffer.set_caret(at, false);
                        d.view.scroll_to_caret = true;
                    }
                }
            }
            CommandId::SortLinesAscending
            | CommandId::SortLinesDescending
            | CommandId::UniqueLines
            | CommandId::SortLinesByLength
            | CommandId::SortLinesByNumber
            | CommandId::SortWords
            | CommandId::ReverseLines
            | CommandId::JoinLines
            | CommandId::ShuffleLines
            | CommandId::Uppercase
            | CommandId::Lowercase => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::SortLinesAscending => d.buffer.sort_lines(false),
                        CommandId::SortLinesDescending => d.buffer.sort_lines(true),
                        CommandId::UniqueLines => d.buffer.unique_lines(),
                        CommandId::SortLinesByLength => d.buffer.sort_lines_by_length(false),
                        CommandId::SortLinesByNumber => d.buffer.sort_lines_by_number(),
                        CommandId::SortWords => d.buffer.sort_words(),
                        CommandId::ReverseLines => d.buffer.reverse_lines(),
                        CommandId::JoinLines => d.buffer.join_lines(),
                        CommandId::ShuffleLines => {
                            d.buffer.shuffle_lines(crate::snippets::random())
                        }
                        CommandId::Uppercase => d.buffer.change_case(true),
                        _ => d.buffer.change_case(false),
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SplitIntoLines => self.split_into_lines(),
            CommandId::SortLinesByColumn => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let read_only = d.buffer.is_read_only();
                    let moved = d.buffer.sort_by_column();
                    d.view.scroll_to_caret = true;
                    if !moved && !read_only {
                        self.say(Level::Info, t.sort_column_same.to_owned());
                    }
                }
            }
            CommandId::AlignColumns | CommandId::ShrinkColumns => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let read_only = d.buffer.is_read_only();
                    let found = d.buffer.columns(command == CommandId::AlignColumns);
                    d.view.scroll_to_caret = true;
                    if !found && !read_only {
                        self.say(Level::Info, t.columns_nothing.to_owned());
                    }
                }
            }
            CommandId::ToMarkdownTable | CommandId::MarkdownTableToCsv => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let read_only = d.buffer.is_read_only();
                    let to_markdown = command == CommandId::ToMarkdownTable;
                    let found = d.buffer.convert_table(to_markdown);
                    d.view.scroll_to_caret = true;
                    if !found && !read_only {
                        let why = if to_markdown {
                            t.columns_nothing
                        } else {
                            t.markdown_table_nothing
                        };
                        self.say(Level::Info, why.to_owned());
                    }
                }
            }
            CommandId::NumberLines => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.number_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SwapCase => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.swap_case();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::RemoveAccents
            | CommandId::ReverseText
            | CommandId::TransposeCharacters
            | CommandId::TransposeWords => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::RemoveAccents => d.buffer.remove_accents(),
                        CommandId::ReverseText => d.buffer.reverse_text(),
                        CommandId::TransposeWords => d.buffer.transpose_words(),
                        _ => d.buffer.transpose_characters(),
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectInsideBrackets => {
                if let Some(d) = self.active_document_mut() {
                    let text: Vec<char> = d.buffer.text().chars().collect();
                    let sel = d.buffer.selection().range();
                    if let Some((open, close)) =
                        crate::matching::enclosing_brackets(&text, sel.start, sel.end)
                    {
                        // What is inside the pair, then the pair itself, then
                        // the inside of the next pair out.
                        let (anchor, head) = if sel.start == open && sel.end == close + 1 {
                            match crate::matching::enclosing_brackets(&text, open, close + 1) {
                                Some((o, c)) => (o + 1, c),
                                None => (open, close + 1),
                            }
                        } else if sel.start == open + 1 && sel.end == close {
                            (open, close + 1)
                        } else {
                            (open + 1, close)
                        };
                        d.buffer.select(anchor, head);
                        d.view.scroll_to_caret = true;
                    }
                }
            }
            CommandId::TrimFinalNewlines => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.trim_final_newlines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::RemoveBlankLines => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let before = d.buffer.rope().len_lines();
                    d.buffer.remove_blank_lines();
                    let removed = before - d.buffer.rope().len_lines();
                    d.view.scroll_to_caret = true;
                    let text = if removed == 0 {
                        t.blank_none.to_owned()
                    } else {
                        fill(t.blank_removed, &[&removed])
                    };
                    self.say(Level::Info, text);
                }
            }
            CommandId::TrimTrailingWhitespace => {
                if let Some(d) = self.active_document_mut() {
                    let n = d.buffer.trim_trailing_whitespace();
                    let text = fill(self.strings().trimmed_lines, &[&n]);
                    self.say(Level::Info, text);
                }
            }
            CommandId::Fold | CommandId::Unfold | CommandId::FoldAll | CommandId::UnfoldAll => {
                self.fold_command(command)
            }
            CommandId::FoldLevel1
            | CommandId::FoldLevel2
            | CommandId::FoldLevel3
            | CommandId::FoldLevel4
            | CommandId::FoldLevel5
            | CommandId::FoldLevel6
            | CommandId::FoldLevel7 => self.fold_command(command),
            CommandId::CopyWithColors => crate::rich_copy::copy(self),
            CommandId::CopyAsMarkdown => self.copy_as_markdown(),
            CommandId::CopyLineLink => self.copy_line_link(),
            CommandId::OpenLineLink => self.open_line_link(),
            CommandId::EncodeSelection => self.encode_selection_pick(),
            CommandId::DecodeSelection => self.decode_selection(),
            CommandId::EscapeString => self.escape_string(true),
            CommandId::UnescapeString => self.escape_string(false),
            CommandId::InsertValue => self.insert_value_pick(),
            CommandId::Rewrap => self.rewrap(),
            CommandId::Calculate => self.calculate(),
            CommandId::SumSelection => self.sum_selection(),
            CommandId::StraightenQuotes => self.straighten_quotes(),
            CommandId::RemoveBrackets => self.remove_brackets(),
            CommandId::WrapWithTag => self.wrap_with_tag(),
            CommandId::RemoveTag => self.remove_tag(),
            CommandId::GoToMatchingTag => self.go_to_matching_tag(),
            CommandId::CopyRelativePath => self.copy_path(false),
            CommandId::CopyPathAndLine => self.copy_path(true),
            CommandId::AlignLines => self.align_lines(),
            CommandId::ToggleValue => self.toggle_value(),
            CommandId::ConvertNumberBase => self.convert_number_base(),
            CommandId::KeepMatchingLines => self.filter_lines(true),
            CommandId::DeleteMatchingLines => self.filter_lines(false),
            CommandId::ToggleQuotes => self.toggle_quotes(),
            CommandId::CopyAppend => self.copy_append(false),
            CommandId::CutAppend => self.copy_append(true),
            CommandId::PasteFromHistory => {
                if self.active.is_some() {
                    self.open_palette(crate::palette::Mode::Clipboard);
                }
            }
            CommandId::IncrementNumber | CommandId::DecrementNumber => {
                let by = if command == CommandId::IncrementNumber {
                    1
                } else {
                    -1
                };
                if let Some(d) = self.active_document_mut()
                    && d.buffer.step_numbers(by)
                {
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::MarkdownBold
            | CommandId::MarkdownItalic
            | CommandId::MarkdownStrikethrough
            | CommandId::MarkdownCode
            | CommandId::MarkdownLink
            | CommandId::MarkdownHeading
            | CommandId::MarkdownBulletList
            | CommandId::MarkdownNumberedList
            | CommandId::MarkdownTaskList
            | CommandId::MarkdownToggleTask
            | CommandId::MarkdownRenumberList
            | CommandId::MarkdownPromoteHeading
            | CommandId::MarkdownDemoteHeading
            | CommandId::MarkdownInsertFootnote
            | CommandId::MarkdownQuote
            | CommandId::MarkdownTable
            | CommandId::MarkdownTableInsertRow
            | CommandId::MarkdownTableInsertColumn
            | CommandId::MarkdownTableDeleteColumn
            | CommandId::MarkdownTableAlignColumn
            | CommandId::MarkdownTableMoveColumnLeft
            | CommandId::MarkdownTableMoveColumnRight
            | CommandId::MarkdownTableSortByColumn
            | CommandId::MarkdownTableOfContents => self.markdown_tool(command),
            CommandId::OpenLink => {
                if let Some(index) = self.active {
                    let at = self.docs[index].buffer.selection().head;
                    if !self.follow_link(index, at) {
                        let t = self.strings();
                        self.say(Level::Info, t.no_link.to_owned());
                    }
                }
            }
            CommandId::SnakeCase
            | CommandId::CamelCase
            | CommandId::PascalCase
            | CommandId::KebabCase
            | CommandId::ConstantCase => {
                use vyron_editor::Case;
                let case = match command {
                    CommandId::SnakeCase => Case::Snake,
                    CommandId::CamelCase => Case::Camel,
                    CommandId::PascalCase => Case::Pascal,
                    CommandId::KebabCase => Case::Kebab,
                    _ => Case::Constant,
                };
                if let Some(d) = self.active_document_mut() {
                    d.buffer.code_case(case);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::IndentWithSpaces | CommandId::IndentWithTabs => {
                let spaces = command == CommandId::IndentWithSpaces;
                if let Some(d) = self.active_document_mut() {
                    let n = d.buffer.convert_indentation(spaces);
                    let t = self.strings();
                    self.say(Level::Info, fill(t.indent_converted, &[&n.to_string()]));
                }
            }
            CommandId::ToggleWordWrap => {
                let on = !self.config.settings.editor.word_wrap;
                self.change_settings(|s| s.editor.word_wrap = on);
            }
            CommandId::JsonMinify => self.json_minify(),
            CommandId::CopyJsonPath => self.json_copy_path(),
            CommandId::JsonSortKeys => self.json_sort_keys(),
            CommandId::ToggleSpellCheck => self.toggle_spell_check(),
            _ => return false,
        }
        true
    }
}
