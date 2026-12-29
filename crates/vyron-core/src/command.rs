//! The commands of VYRON.
//!
//! A command is something the user can ask for: from a menu, a shortcut or the
//! command palette. Each one has a stable identifier, used in the settings to
//! bind it to a shortcut (`"file.save" = "Mod+S"`).

use std::fmt;
use std::str::FromStr;

/// Every command of VYRON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CommandId {
    /// Create an empty, untitled document.
    NewFile,
    /// Opens a new file holding the selected text, or the line of the caret, in the same language.
    NewFileFromSelection,
    /// Cuts the selected text, or the line of the caret, into a new file in the same language.
    MoveSelectionToNewFile,
    /// Choose a file and open it.
    OpenFile,
    /// Choose a folder and open it as the project.
    OpenFolder,
    /// Open a project by its address on a Git host, without cloning it.
    OpenOnlineProject,
    /// The online projects kept on this computer: their size, updating and removing them.
    ShowOnlineProjects,
    /// The folders of the online project open that are to be downloaded.
    OnlineFolders,
    /// Open a folder of another computer, by `ssh`.
    OpenSshFolder,
    /// Where the project open is with its computer: the connection, what is not there yet.
    ShowSshFolder,
    /// A folder opened before, chosen by its name.
    OpenRecent,
    /// Save the active document.
    Save,
    /// Save the active document under another name.
    SaveAs,
    /// Saves the active file as it is: no formatting, no trimming.
    SaveWithoutFormatting,
    /// Save every modified document.
    SaveAll,
    /// Turns saving without being asked on (after a moment) or off.
    ToggleAutoSave,
    /// Reads the file of the document again, in place of its unsaved changes.
    RevertFile,
    /// Close the active tab.
    CloseTab,
    /// Close every tab but the active one.
    CloseOtherTabs,
    /// Close the tabs without unsaved changes.
    CloseSavedTabs,
    /// Close every tab.
    CloseAllTabs,
    /// Closes the tabs to the right of the one shown; pinned tabs stay.
    CloseTabsToRight,
    /// Closes the tabs left of the one shown, but the pinned ones.
    CloseTabsToLeft,
    /// Orders the tabs by the name of their file; the pinned ones stay first.
    SortTabsByName,
    /// Orders the tabs by the folder of their file, then by name.
    SortTabsByFolder,
    /// Orders the tabs by the type of their file, then by name.
    SortTabsByType,
    /// Pin the active tab at the left, out of reach of the closings of several
    /// tabs, or unpin it.
    TogglePinTab,
    /// Moves the tab shown one place to the left.
    MoveTabLeft,
    /// Moves the tab shown one place to the right.
    MoveTabRight,
    /// Shows the tab at place 1.
    GoToTab1,
    /// Shows the tab at place 2.
    GoToTab2,
    /// Shows the tab at place 3.
    GoToTab3,
    /// Shows the tab at place 4.
    GoToTab4,
    /// Shows the tab at place 5.
    GoToTab5,
    /// Shows the tab at place 6.
    GoToTab6,
    /// Shows the tab at place 7.
    GoToTab7,
    /// Shows the tab at place 8.
    GoToTab8,
    /// Shows the last tab.
    GoToLastTab,
    /// Open again the last file whose tab was closed, the caret where it was.
    ReopenClosedTab,
    /// Lists the tabs closed, to open one of them again where it was.
    ReopenClosedTabFrom,
    /// Opens again every tab closed, each in its place.
    ReopenAllClosedTabs,
    /// Empties the list of the tabs closed.
    ForgetClosedTabs,
    /// Close the project folder.
    CloseFolder,
    /// Trusts the folder open: its language servers start, and git runs
    /// in it.
    TrustFolder,
    /// Leave VYRON.
    Quit,
    /// Undo the last change.
    Undo,
    /// Redo the change that was undone.
    Redo,
    /// Select the whole document.
    SelectAll,
    /// Find a file of the project by typing a few letters of its name.
    GoToFile,
    /// Go to a line of the document.
    GoToLine,
    /// Lists the functions, types… of the document, to go to one.
    GoToSymbol,
    /// Searches the functions, types… of the whole project, to go to one.
    GoToSymbolInProject,
    /// Go back where the caret was before the last jump.
    GoBack,
    /// Go forward again, after going back.
    GoForward,
    /// Goes to where the text was last changed; again, to the change before.
    GoLastEdit,
    /// Go to the next block of lines changed since the last commit.
    NextChange,
    /// Go to the previous block of lines changed since the last commit.
    PreviousChange,
    /// Put a bookmark on the line of the caret, or take it away.
    ToggleBookmark,
    /// Go to the next bookmark, in this file or the next one.
    NextBookmark,
    /// Go to the previous bookmark.
    PreviousBookmark,
    /// Take away every bookmark.
    ClearBookmarks,
    /// Find in the document.
    Find,
    /// Find and replace in the document.
    Replace,
    /// Go to the next match.
    FindNext,
    /// Go to the previous match.
    FindPrevious,
    /// Select the word, then its next occurrence.
    SelectNextOccurrence,
    /// Puts the carets back where they were (a caret added too many, a click elsewhere).
    CursorUndo,
    /// Moves the carets forth again after Cursor Undo.
    CursorRedo,
    /// To the start of the part of a word on the left: `parse|Http`, `user_|id`.
    SubwordLeft,
    /// To the end of the part of a word on the right.
    SubwordRight,
    /// Extends the selection to the part of a word on the left.
    SelectSubwordLeft,
    /// Extends the selection to the part of a word on the right.
    SelectSubwordRight,
    /// Removes the part of a word before the caret.
    DeleteSubwordLeft,
    /// Removes the part of a word after the caret.
    DeleteSubwordRight,
    /// Removes the selection, or the line before the caret: back to its indentation, then to its start.
    DeleteToLineStart,
    /// Removes the selection, or the line after the caret; at its end, joins the next line.
    DeleteToLineEnd,
    /// Select every place of the word, with a caret at each.
    SelectAllOccurrences,
    /// Grow the selection one step: word, string, brackets, line, all.
    ExpandSelection,
    /// Take the selection back one step it grew.
    ShrinkSelection,
    /// Add a caret on the line above.
    AddCaretAbove,
    /// Add a caret on the line below.
    AddCaretBelow,
    /// Grow the selection in columns one line up.
    ColumnSelectUp,
    /// Grow the selection in columns one line down.
    ColumnSelectDown,
    /// Scrolls the text one line up, the caret where it is.
    ScrollLineUp,
    /// Scrolls the text one line down, the caret where it is.
    ScrollLineDown,
    /// Scrolls so that the caret's line is in the middle of the view, then at its top, then at its bottom, at each press.
    RecenterCaret,
    /// Moves the caret to the middle of the view, then to its top, then to its bottom, at each press, without scrolling.
    CaretInView,
    /// Moves the caret up to the blank line before the paragraph.
    PreviousParagraph,
    /// Moves the caret down to the blank line after the paragraph.
    NextParagraph,
    /// Extends the selection up to the blank line before the paragraph.
    SelectToPreviousParagraph,
    /// Extends the selection down to the blank line after the paragraph.
    SelectToNextParagraph,
    /// Selects the paragraph of the caret; again, the next one joins.
    SelectParagraph,
    /// Selects the whole lines of the selection; again, the next line too.
    SelectLines,
    /// Swaps the paragraph of the caret with the one above.
    MoveParagraphUp,
    /// Swaps the paragraph of the caret with the one below.
    MoveParagraphDown,
    /// Copies the paragraph of the caret below it, a blank line between.
    DuplicateParagraph,
    /// Deletes the paragraph of the caret and the blank lines after it.
    DeleteParagraph,
    /// Sorts the paragraphs of the selection, or of the file; again, the other way.
    SortParagraphs,
    /// Sorts the paragraphs of the selection, or of the file, by their length; again, the other way.
    SortParagraphsByLength,
    /// Puts the paragraphs of the selection, or of the file, the other way round.
    ReverseParagraphs,
    /// Puts the paragraphs of the selection, or of the file, in a random order.
    ShuffleParagraphs,
    /// Joins the paragraph of the caret with the next one.
    MergeParagraphs,
    /// Scrolls half a page up; the caret moves as much.
    ScrollHalfPageUp,
    /// Scrolls half a page down; the caret moves as much.
    ScrollHalfPageDown,
    /// Move the edge of the selection in columns one column left.
    ColumnSelectLeft,
    /// Move the edge of the selection in columns one column right.
    ColumnSelectRight,
    /// A caret at the end of each line of the selection.
    CaretsAtLineEnds,
    /// Keep only the main caret.
    SingleCaret,
    /// Find in every file of the project.
    FindInProject,
    /// Replace a text in every file of the project.
    ReplaceInProject,
    /// Comment or uncomment the selected lines.
    ToggleComment,
    /// Copy the selected lines below them.
    DuplicateLine,
    /// Writes the selection once more right after it.
    DuplicateSelection,
    /// Move the selected lines up.
    MoveLineUp,
    /// Move the selected lines down.
    MoveLineDown,
    /// Delete the selected lines.
    DeleteLine,
    /// Copy the selected lines above them.
    CopyLineUp,
    /// Copy the selected lines below them.
    CopyLineDown,
    /// A new line below the caret's, wherever the caret is in its line.
    InsertLineBelow,
    /// A new line above the caret's.
    InsertLineAbove,
    /// Put the selection, or the line, in a block comment, or take it out.
    ToggleBlockComment,
    /// Go to the bracket that matches the one at the caret.
    GoToBracket,
    /// Select what is between the nearest brackets around the caret; again, the brackets too, then the next pair out.
    SelectInsideBrackets,
    /// Moves the caret to the other tag of the pair: from the opening tag to
    /// the closing one, and back.
    GoToMatchingTag,
    /// The first letter of each word in capitals.
    TitleCase,
    /// Writes the selection as sentences: a capital at the start of each.
    SentenceCase,
    /// Writes each name selected, or the word of the caret, in snake_case.
    SnakeCase,
    /// Writes each name selected, or the word of the caret, in camelCase.
    CamelCase,
    /// Writes each name selected, or the word of the caret, in PascalCase.
    PascalCase,
    /// Writes each name selected, or the word of the caret, in kebab-case.
    KebabCase,
    /// Writes each name selected, or the word of the caret, in CONSTANT_CASE.
    ConstantCase,
    /// Turns the indentation of every line into spaces; new lines follow.
    IndentWithSpaces,
    /// Turns the indentation of every line into tabs; new lines follow.
    IndentWithTabs,
    /// Writes each selection again in an encoding chosen in a list: Base64,
    /// Base64 URL, URL, hexadecimal, HTML or Unicode escapes.
    EncodeSelection,
    /// Takes a layer of encoding off each selection (Base64, URL, hexadecimal,
    /// HTML or Unicode escapes), found by itself.
    DecodeSelection,
    /// Writes each selection as the inside of a string literal:
    /// backslashes, double quotes, line breaks and tabs escaped.
    EscapeString,
    /// Writes the escapes of each selection as the characters they stand
    /// for: `\n`, `\t`, `\"`, `\u00e9`, `\u{1F600}`, `\x41`.
    UnescapeString,
    /// Writes a value at each caret, chosen in a list: a UUID, the date, the
    /// time, a Unix timestamp, a colour or placeholder text.
    InsertValue,
    /// Lays the selected lines, or the paragraph of the caret, out again to the
    /// width of the first ruler (80 without one): comments keep their marker,
    /// quotes and list items their prefix.
    Rewrap,
    /// Calculates the selected expressions, or the calculation that ends at the
    /// caret, and writes the value.
    Calculate,
    /// Adds up the numbers of the selection, or of the whole text: how many, sum, mean, smallest, largest; the sum is copied.
    SumSelection,
    /// Turns the quotes of the string at the caret to the next kind its
    /// language allows, escapes moved with them.
    ToggleQuotes,
    /// Writes the curly quotes, guillemets and ellipses of the selection, or of the whole text, as the straight ones of code.
    StraightenQuotes,
    /// Takes away the closest brackets or quotes around each caret, keeping
    /// what they hold.
    RemoveBrackets,
    /// Wraps each selection, or the line of each caret, in a tag with both
    /// names selected to type another.
    WrapWithTag,
    /// Takes away the tags of the element around the caret, keeping what it
    /// holds.
    RemoveTag,
    /// Toggles the value at each caret: true and false, yes and no, && and ||…
    ToggleValue,
    /// Writes the number at each caret in its next base: decimal, hexadecimal, binary.
    ConvertNumberBase,
    /// Aligns the selected lines, or the block of the caret, on their `=`, `=>`,
    /// `:=` or `:`.
    AlignLines,
    /// Lines up the columns of a CSV, a TSV or a table, in the selection or
    /// everywhere.
    AlignColumns,
    /// Takes away the spaces around the fields of a CSV, a TSV or a table.
    ShrinkColumns,
    /// Makes a Markdown table of CSV, TSV or columns.
    ToMarkdownTable,
    /// Makes CSV of a Markdown table.
    MarkdownTableToCsv,
    /// Keeps only the lines where the search of the file finds something.
    KeepMatchingLines,
    /// Removes the lines where the search of the file finds something.
    DeleteMatchingLines,
    /// Sort the selected lines, or every line, from A to Z.
    SortLinesAscending,
    /// Sort the selected lines, or every line, from Z to A.
    SortLinesDescending,
    /// Remove the lines already seen above them.
    UniqueLines,
    /// Removes the blank lines of the selection, or of the whole file.
    RemoveBlankLines,
    /// Sorts the lines, shortest first, in the selection or everywhere.
    SortLinesByLength,
    /// Sorts the lines by the first number each one holds, in the selection or everywhere.
    SortLinesByNumber,
    /// Sorts the words of the selection, or of the line.
    SortWords,
    /// Sorts the rows of a CSV, a TSV or columns lined up with spaces by the
    /// column of the caret; again, the other way.
    SortLinesByColumn,
    /// Puts the lines in the reverse order, in the selection or everywhere.
    ReverseLines,
    /// Numbers the selected lines, or numbers them again.
    NumberLines,
    /// Puts the selected lines, or all lines, in a random order.
    ShuffleLines,
    /// Join the selected lines, or the line of the caret with the next.
    JoinLines,
    /// Puts a list on one line one item per line: the arguments around the caret, the selection, or the line, split at its commas, semicolons, pipes or tabs.
    SplitIntoLines,
    /// Put the selection, or the word of the caret, in capitals.
    Uppercase,
    /// Put the selection, or the word of the caret, in small letters.
    Lowercase,
    /// Inverts the case of the selection, or of the word of the caret.
    SwapCase,
    /// Writes the selection, or the word of the caret, without accents: é becomes e, œ oe, ß ss.
    RemoveAccents,
    /// Writes each selection, or the word of each caret, backwards.
    ReverseText,
    /// Swaps the characters on each side of the caret; at the end of a line, the last two.
    TransposeCharacters,
    /// Swaps the word of each caret with the one after it.
    TransposeWords,
    /// Add one to the number at each caret.
    IncrementNumber,
    /// Take one from the number at each caret.
    DecrementNumber,
    /// Paste one of the last copies, chosen in a list.
    PasteFromHistory,
    /// Adds the selection, or the line of the caret, to the end of the last copy, on a line of its own.
    CopyAppend,
    /// Cuts the selection, or the line of the caret, and adds it to the end of the last copy.
    CutAppend,
    /// Copies the selection, or the line of the caret, with the colors of the
    /// theme: pasted in a document, a slide or a mail, the code keeps them.
    CopyWithColors,
    /// Copies the selection, or the line of the caret, as a Markdown block of code.
    CopyAsMarkdown,
    /// Copies the path of the file from the folder of the project.
    CopyRelativePath,
    /// Copies the path of the file with the line of the caret, or the lines of
    /// the selection: src/main.rs:12-18.
    CopyPathAndLine,
    /// Start or stop recording the keys typed in the editor.
    ToggleMacroRecording,
    /// Play the keys recorded again.
    PlayMacro,
    /// Keep the keys recorded as a command of the person.
    KeepMacro,
    /// The commands the person made of others.
    ShowOwnCommands,
    /// Remove the spaces and tabs at the end of every line.
    TrimTrailingWhitespace,
    /// Collapses the blank lines at the end of the file to a single final line break.
    TrimFinalNewlines,
    /// Fold the block around the caret.
    Fold,
    /// Open the folded block of the caret.
    Unfold,
    /// Fold every block of the document.
    FoldAll,
    /// Open every folded block.
    UnfoldAll,
    /// Fold the blocks at depth 1, the outer ones open.
    FoldLevel1,
    /// Fold the blocks at depth 2, the outer ones open.
    FoldLevel2,
    /// Fold the blocks at depth 3, the outer ones open.
    FoldLevel3,
    /// Fold the blocks at depth 4, the outer ones open.
    FoldLevel4,
    /// Fold the blocks at depth 5, the outer ones open.
    FoldLevel5,
    /// Fold the blocks at depth 6, the outer ones open.
    FoldLevel6,
    /// Fold the blocks at depth 7, the outer ones open.
    FoldLevel7,
    /// Show the commands, to search and run one.
    CommandPalette,
    /// Split the editor in two, or join its two sides.
    SplitEditor,
    /// Split the editor in two, one side above the other; or join them.
    SplitEditorDown,
    /// Put the two sides of the split editor side by side, or one above the other.
    ToggleSplitOrientation,
    /// Choose the left side of the split editor.
    FocusLeftSide,
    /// Choose the right side of the split editor.
    FocusRightSide,
    /// Put the keyboard on the next area of the window.
    NextArea,
    /// Put the keyboard on the previous area of the window.
    PreviousArea,
    /// Show or hide the left sidebar.
    ToggleLeftSidebar,
    /// Show or hide the right sidebar.
    ToggleRightSidebar,
    /// Show or hide the bottom panel.
    ToggleBottomPanel,
    /// Switch between the dark and the light theme.
    ToggleTheme,
    /// Make the interface bigger.
    ZoomIn,
    /// Make the interface smaller.
    ZoomOut,
    /// Give the interface its normal size.
    ZoomReset,
    /// Makes the text of the editor one point bigger.
    EditorZoomIn,
    /// Makes the text of the editor one point smaller.
    EditorZoomOut,
    /// Gives the text of the editor its first size back.
    EditorZoomReset,
    /// Go to the next tab.
    NextTab,
    /// Go to the previous tab.
    PreviousTab,
    /// Show the preferences.
    OpenSettings,
    /// Open the settings file in the editor.
    OpenSettingsFile,
    /// Read the settings and the themes again.
    ReloadSettings,
    /// Show the Explorer in the left sidebar.
    ShowExplorer,
    /// Shows the outline of the document: its functions, types, fields.
    ShowOutline,
    /// Opens the assistant and puts the keyboard in its question; the
    /// selection, or the active file, goes with it.
    AskAssistant,
    /// Has the assistant rewrite the selected lines (or write code at the
    /// caret) as asked, its change shown line by line to accept or reject.
    EditWithAssistant,
    /// Has the assistant fix the problem the language server reports at
    /// the caret: its lines and its message go to it, the fix is shown
    /// line by line to accept or reject.
    FixWithAssistant,
    /// Opens the assistant with its agent on: a task it does alone in the
    /// project, a step at a time, each change kept to be undone.
    AskAgent,
    /// Turns on or off the suggestions of the assistant as you type: a
    /// moment after the last key, what may follow the caret, in grey; Tab
    /// takes it.
    ToggleInlineSuggestions,
    /// Asks the assistant now what may follow the caret, even with the
    /// suggestions off.
    SuggestCode,
    /// Starts debugging the active file (built first when it must be), or lets the program go on when it is stopped.
    StartDebugging,
    /// Stops the program debugged.
    StopDebugging,
    /// Stops the program debugged and starts it again.
    RestartDebugging,
    /// Pauses the program debugged.
    PauseDebugging,
    /// Runs the line where the program stopped, without going into the functions it calls.
    StepOver,
    /// Goes into the function called on the line where the program stopped.
    StepInto,
    /// Runs until the function where the program stopped returns.
    StepOut,
    /// Puts a breakpoint on the line of the caret, or takes it away.
    ToggleBreakpoint,
    /// Asks when the breakpoint of the line of the caret stops.
    EditBreakpoint,
    /// Lists the programs that run, to debug one.
    AttachDebugger,
    /// Takes away every breakpoint.
    RemoveAllBreakpoints,
    /// Shows the debugger in the bottom panel.
    ShowDebugger,
    /// Refresh the tree of the project.
    RefreshExplorer,
    /// Show the Git view in the left sidebar.
    ShowGit,
    /// Commit what is staged (or every change).
    GitCommit,
    /// Stage every change.
    GitStageAll,
    /// Show the differences of the document with its last commit.
    GitDiff,
    /// Code Timeline: every version of the file (commits and saves), on a
    /// line, compared with the text now; any of them can be put back.
    ShowTimeline,
    /// The files the agent changed or deleted, with a copy of each as it
    /// was, to be put back even after VYRON was closed.
    ShowAgentFiles,
    /// AI Journal: what the agents did, what they asked and what was
    /// answered, task by task.
    ShowAiJournal,
    /// Dependency Guardian: the dependencies of the project, and, when
    /// asked, their updates and known vulnerabilities.
    ShowDependencies,
    /// Writes the software bill of materials of the project (CycloneDX): its
    /// dependencies and, once checked, their known vulnerabilities.
    ExportSbom,
    /// Code Radar: the TODO and FIXME of the project with their age, and the
    /// secrets forgotten in the code.
    ShowRadar,
    /// Project Graph: which file of the project uses which, drawn as a graph,
    /// with the circles of files that use each other.
    ShowGraph,
    /// What changing the function at the caret may break.
    WhatMayBreak,
    /// Project Memory: the notes, decisions and warnings of the team, kept in\n`.vyron/memory.json` and pinned to lines of the code.
    ShowMemory,
    /// Writes an entry of Project Memory pinned to the line of the caret.
    PinNote,
    /// Visual Pipeline: the continuous integration of the project (GitHub Actions,
    /// GitLab CI) drawn as a graph of its jobs.
    ShowPipeline,
    /// Merge Requests: what people propose for the project on its server, read,
    /// talked about and merged.
    ShowReviews,
    /// Team: the server of the team of the person, who is on the project, and the
    /// notes they share.
    ShowTeam,
    /// Regex Lab: a regular expression tried on a text, its matches and groups,
    /// explained piece by piece.
    ShowRegexLab,
    /// Send the request of a .http (or .rest) file at the caret, and show its response
    /// in the bottom panel.
    SendHttpRequest,
    /// Code Tours: the guided walks of the project through its code (.tours/*.tour, the
    /// format of CodeTour).
    ShowTours,
    /// Add the line of the caret as a step of the tour being recorded.
    AddTourStep,
    /// Opens the Performance Observatory: a command run under watch, what it costs.
    ShowObservatory,
    /// Opens Build Flow: a Rust build crate by crate, and its critical path.
    ShowBuildFlow,
    /// Opens Build Center: the builds in any language, their errors and their history.
    ShowBuildCenter,
    /// Opens the development container of the project: what it asks, its start, its stop.
    ShowDevContainer,
    /// Opens the workflows of the project: its steps, run in one gesture.
    ShowWorkflows,
    /// Opens Parallel Workspaces: branches checked out side by side, each with its tabs.
    ShowWorkspaces,
    /// Opens the Knowledge Map: who knows which part of the code.
    ShowKnowledgeMap,
    /// Opens Log Lens: a log file made readable.
    ShowLogLens,
    /// Opens the Data Viewer: CSV and JSON files as tables.
    ShowDataViewer,
    /// Opens the Env Inspector: the .env files and the variables the code reads.
    ShowEnvInspector,
    /// Shows the Work Journal: what was done each day.
    ShowWorkJournal,
    /// Shows the Code Playground: a piece of code run at once.
    ShowCodePlayground,
    /// Opens Unicode Guard: the characters of the code that are not what they\nlook like.
    ShowUnicodeGuard,
    /// Opens Test Radar: the tests of the project run, read and kept run after\nrun.
    ShowTestRadar,
    /// Runs the test at the caret in Test Radar.
    RunTestAtCaret,
    /// Runs the tests in Test Radar, and measures the lines they run.
    MeasureTriedLines,
    /// Opens Color Studio: the colours of the code in one palette, their\ncontrast and their near duplicates.
    ShowColorStudio,
    /// Opens Changelog Writer: the changelog of the next release, from the\ncommits since the last tag.
    ShowChangelogWriter,
    /// Shows what makes the Git repository heavy, its whole history counted
    /// (Repo Weight).
    ShowRepoWeight,
    /// Shows the ports listening on this computer, the process behind each,
    /// and the ports the project asks for that something else holds (Port Monitor).
    ShowPortMonitor,
    /// Opens Database Studio: the SQLite files and PostgreSQL servers of the
    /// project, their tables, SQL and its plan.
    ShowDatabaseStudio,
    /// Opens the Security Scanner: the weaknesses of the project's code, with
    /// their CWE, their OWASP category and how to fix them.
    ShowSecurityScanner,
    /// Opens the Decoder: layers of encoding taken off, JSON Web Tokens read and
    /// checked, hashes recognised.
    ShowDecoder,
    /// Opens the Web Security Check: the security headers, cookies and CORS of a
    /// site of one's own, and the configuration that fixes them.
    ShowWebSecurity,
    /// Opens Secret History: the keys, tokens and passwords that any commit of the
    /// Git history ever added, even those deleted from the code since.
    ShowSecretHistory,
    /// Opens Threat Model: the model reads a brief of the project and writes its
    /// STRIDE threat model, with a defence for each threat.
    ShowThreatModel,
    /// Opens the Security Lab: one's own web site visited and read for what it gives away, the files that should not be public, the strength of its session tokens.
    ShowSecurityLab,
    /// Game Studio: the video game of the project, new games and the model as game designer.
    ShowGameStudio,
    /// Opens the Model Studio: files of model weights read and checked, the memory a model needs, data sets checked, training curves read, new model projects.
    ShowModelStudio,
    /// Opens the Security Toolkit: one's own hosts, certificates, domains and passwords checked, as in the toolbox of a security distribution, without attacks.
    ShowSecurityToolkit,
    /// The assistant explains the selection, or the file.
    ExplainWithAi,
    /// The assistant writes the documentation comments of the selection, or the file; the change is shown first.
    DocumentWithAi,
    /// The assistant writes the tests of the selection, or the file; the change is shown first.
    TestsWithAi,
    /// The assistant makes the selection, or the file, faster; the change is shown first.
    OptimizeWithAi,
    /// The assistant makes the selection, or the file, simpler; the change is shown first.
    SimplifyWithAi,
    /// Has the model correct the spelling, grammar and punctuation of the prose of the selection or the file, in its own language, without touching the code.
    ProofreadWithAi,
    /// Turns the spell checker of the editor on or off.
    ToggleSpellCheck,
    /// The assistant writes the message of the next commit from the changes.
    WriteCommitMessage,
    /// AI Shell: a sentence becomes a shell command, and the terminal is explained.
    ShowAiShell,
    /// AI Review: the changes not yet committed reviewed by the model.
    ShowAiReview,
    /// AI Translate: the code written in another language.
    ShowAiTranslate,
    /// One request sent to several models, their answers side by side.
    CompareModels,
    /// Hotspots: the map of the code, each file as big as its lines and as hot
    /// as its commits.
    ShowHotspots,
    /// Project health: what the tools found, in the order to deal with it.
    ShowProjectHealth,
    /// Shows what the next commit, or the branch, touches, and what the
    /// score of the project would become.
    UnderstandChange,
    /// Searches the project by meaning: a question in plain words finds the
    /// code that answers it.
    SearchByMeaning,
    /// Put back the lines of the last commit in place of the block at the caret.
    RevertChange,
    /// Stages the changed block under the caret only: the rest of the file stays out of the next commit.
    StageChange,
    /// Read the state of the repository again.
    GitRefresh,
    /// Lists the branches, to check one out.
    GitSwitchBranch,
    /// Makes a new branch from the commit checked out.
    GitCreateBranch,
    /// Clone a project in a folder of the person.
    GitClone,
    /// Merge a branch in the one checked out.
    GitMergeBranch,
    /// Delete a branch of this computer.
    GitDeleteBranch,
    /// Reads what changed on the remotes.
    GitFetch,
    /// Brings the commits of the branch followed.
    GitPull,
    /// Sends the commits of the branch.
    GitPush,
    /// Send the changes of an online project to its host, once reviewed.
    PublishOnline,
    /// Puts the changes aside (git stash): the files go back to the last commit.
    GitStash,
    /// Lists the changes put aside, to bring one back.
    GitStashes,
    /// Shows the commits of every branch as a graph.
    ShowGitHistory,
    /// Copies a link to the lines of the caret on the site of the repository,
    /// at the commit checked out.
    CopyLineLink,
    /// Opens the lines of the caret on the site of the repository, at the
    /// commit checked out.
    OpenLineLink,
    /// Compares the document being edited with what is saved on the disk.
    CompareWithSaved,
    /// Compares the last copy with the document being edited, or with its selection.
    CompareWithClipboard,
    /// Compares the document being edited with another file of the project.
    CompareWithFile,
    /// Shows the file being edited byte by byte.
    OpenInHexViewer,
    /// Shows the extensions in the left sidebar: those installed and the
    /// catalog.
    ShowExtensions,
    /// Installs an extension from a folder: its `extension.toml` and its
    /// WebAssembly module.
    InstallExtension,
    /// Edits with a real Neovim (the configuration and the plugins of the
    /// user, shared with Neovide), or goes back to the editor of VYRON.
    ToggleNeovim,
    /// Shows the terminal and gives it the keyboard, or hides it.
    ToggleTerminal,
    /// Opens another terminal.
    NewTerminal,
    /// Shows another shell beside the terminal; again, joins them back into tabs.
    SplitTerminal,
    /// Opens the gallery of the themes of the terminal.
    ChooseTerminalTheme,
    /// Opens the whole text of the terminal shown, history included, in a new tab.
    TerminalOutputToEditor,
    /// Closes the terminal shown, and stops its shell.
    KillTerminal,
    /// Empties the screen and the history of the terminal shown.
    ClearTerminal,
    /// Gives the terminal shown a name of its own.
    RenameTerminal,
    /// Sends the selected text, or the line of the caret, to the terminal and runs it.
    RunSelectionInTerminal,
    /// Lists the tasks of the project (build, test, run…) to run one in the terminal.
    RunTask,
    /// Runs the build task of the project.
    RunBuildTask,
    /// Runs the test task of the project.
    RunTestTask,
    /// Runs the last task again.
    RerunLastTask,
    /// Shows the versions of the languages the project asks for, those of this computer, and the profile of the tasks.
    ShowProjectTools,
    /// Builds, tests and runs the project in Release rather than in Debug, or back.
    ToggleReleaseProfile,
    /// Shows the suggestions of the language server at the caret.
    TriggerSuggest,
    /// Goes to where the name at the caret is defined.
    GoToDefinition,
    /// Shows the definition of the name at the caret in a card under the line, without leaving the file.
    PeekDefinition,
    /// Goes to where the type of the name at the caret is defined.
    GoToTypeDefinition,
    /// Goes to the implementations of the trait, interface or method at the
    /// caret.
    GoToImplementation,
    /// Lists every use of the name at the caret.
    FindReferences,
    /// Lists the functions that call the one at the caret, and where.
    ShowIncomingCalls,
    /// Lists the functions the one at the caret calls.
    ShowOutgoingCalls,
    /// Lists the types that the type at the caret extends or implements.
    ShowSupertypes,
    /// Lists the types that extend or implement the type at the caret.
    ShowSubtypes,
    /// Follows the link at the caret: a web address in the browser, a file at its line.
    OpenLink,
    /// Turns word wrap on or off: the long lines go on over several rows.
    ToggleWordWrap,
    /// Refuses every change of the file shown, or allows them again.
    ToggleReadOnly,
    /// Renames the name at the caret everywhere it is used.
    RenameSymbol,
    /// Lists what the language server offers to do at the caret: fixes, refactorings.
    CodeAction,
    /// Formats the document with its language server.
    FormatDocument,
    /// Formats the selected lines only.
    FormatSelection,
    /// Sorts the imports of the file and removes those not used.
    OrganizeImports,
    /// Compacts a JSON document onto one line (built-in, no server needed).
    JsonMinify,
    /// Copies the JSON path of the value under the caret, like users[1].name.
    CopyJsonPath,
    /// Sorts the keys of every object of a JSON document in alphabetical
    /// order (built-in, no server needed).
    JsonSortKeys,
    /// Shows the help of the name at the caret.
    ShowHover,
    /// Goes to the next error or warning of the document.
    NextProblem,
    /// Goes to the previous error or warning of the document.
    PreviousProblem,
    /// Shows the list of errors and warnings.
    ShowProblems,
    /// Shows the language server of the document: its state, how to install it.
    LanguageServerInfo,
    /// Stops the language servers; they start again as files need them.
    RestartLanguageServer,
    /// Show only the code: no panels, no bars.
    ToggleFocus,
    /// Shows the Markdown document beside its text, laid out as it will read.
    MarkdownPreview,
    /// Puts the selection, or the word at the caret, in bold; takes it off when it is.
    MarkdownBold,
    /// Puts the selection, or the word at the caret, in italics; takes them off when it is.
    MarkdownItalic,
    /// Strikes the selection, or the word at the caret, through; or not any more.
    MarkdownStrikethrough,
    /// Puts the selection, or the word at the caret, in code; takes it off when it is.
    MarkdownCode,
    /// Makes a link of the selection: the caret goes where the address is written.
    MarkdownLink,
    /// Makes the line of the caret a title, one level deeper each time.
    MarkdownHeading,
    /// Makes the selected lines a list, or plain lines again.
    MarkdownBulletList,
    /// Makes the selected lines a numbered list, or plain lines again.
    MarkdownNumberedList,
    /// Makes the selected lines a list of tasks to tick, or plain lines again.
    MarkdownTaskList,
    /// Checks the tasks of the selected lines, or the caret's; unchecks them when all are done.
    MarkdownToggleTask,
    /// Numbers again the numbered list around the caret, from its first number, level by level.
    MarkdownRenumberList,
    /// Moves the titles of the selected lines, or the caret's, one level up: ## becomes #.
    MarkdownPromoteHeading,
    /// Moves the titles of the selected lines, or the caret's, one level down: # becomes ##.
    MarkdownDemoteHeading,
    /// Inserts a footnote reference at the caret and its note at the end.
    MarkdownInsertFootnote,
    /// Makes the selected lines a quote, or plain lines again.
    MarkdownQuote,
    /// Lays the table at the caret out in columns, or inserts a table to fill in.
    MarkdownTable,
    /// Adds a row with empty cells to the Markdown table, under the caret's.
    MarkdownTableInsertRow,
    /// Adds a column to the Markdown table, after the caret's.
    MarkdownTableInsertColumn,
    /// Takes the caret's column out of the Markdown table.
    MarkdownTableDeleteColumn,
    /// Aligns the caret's column of the Markdown table the next way: as written, left, center, right.
    MarkdownTableAlignColumn,
    /// Moves the caret's column of the Markdown table one place to the left.
    MarkdownTableMoveColumnLeft,
    /// Moves the caret's column of the Markdown table one place to the right.
    MarkdownTableMoveColumnRight,
    /// Sorts the rows of the Markdown table by the caret's column, the head kept.
    MarkdownTableSortByColumn,
    /// Inserts a table of contents linking the titles, or updates the one there is.
    MarkdownTableOfContents,
    /// Reads the file again in the encoding chosen.
    ReopenWithEncoding,
    /// Saves the file in the encoding chosen.
    SaveWithEncoding,
    /// Chooses the line endings the file is saved with (LF or CRLF).
    ChangeLineEnding,
    /// Serves the project on this computer and opens the page of the file in the browser,\nreloaded as it is written.
    LivePreview,
    /// Stops the Live Preview.
    StopLivePreview,
    /// Take a break now.
    TakeBreak,
    /// Opens the guide: every feature explained, and every shortcut.
    ShowGuide,
    /// Lists every command with its shortcut.
    ShowShortcuts,
    /// Writes a bug report for VYRON, to send on GitHub.
    ReportBug,
    /// Looks for a newer version of VYRON, signed, and offers it.
    CheckForUpdates,
    /// Show what VYRON is.
    About,
}

impl CommandId {
    /// The commands that fold to a level, from 1 to 7.
    pub const FOLD_LEVELS: [CommandId; 7] = [
        CommandId::FoldLevel1,
        CommandId::FoldLevel2,
        CommandId::FoldLevel3,
        CommandId::FoldLevel4,
        CommandId::FoldLevel5,
        CommandId::FoldLevel6,
        CommandId::FoldLevel7,
    ];

    /// Every command, in the order of the command palette.
    pub const ALL: [CommandId; 415] = [
        CommandId::NewFile,
        CommandId::NewFileFromSelection,
        CommandId::MoveSelectionToNewFile,
        CommandId::OpenFile,
        CommandId::OpenFolder,
        CommandId::OpenOnlineProject,
        CommandId::ShowOnlineProjects,
        CommandId::OnlineFolders,
        CommandId::OpenSshFolder,
        CommandId::ShowSshFolder,
        CommandId::OpenRecent,
        CommandId::Save,
        CommandId::SaveAs,
        CommandId::SaveWithoutFormatting,
        CommandId::SaveAll,
        CommandId::ToggleAutoSave,
        CommandId::RevertFile,
        CommandId::CloseTab,
        CommandId::CloseOtherTabs,
        CommandId::CloseSavedTabs,
        CommandId::CloseAllTabs,
        CommandId::CloseTabsToRight,
        CommandId::CloseTabsToLeft,
        CommandId::SortTabsByName,
        CommandId::SortTabsByFolder,
        CommandId::SortTabsByType,
        CommandId::TogglePinTab,
        CommandId::MoveTabLeft,
        CommandId::MoveTabRight,
        CommandId::GoToTab1,
        CommandId::GoToTab2,
        CommandId::GoToTab3,
        CommandId::GoToTab4,
        CommandId::GoToTab5,
        CommandId::GoToTab6,
        CommandId::GoToTab7,
        CommandId::GoToTab8,
        CommandId::GoToLastTab,
        CommandId::ReopenClosedTab,
        CommandId::ReopenClosedTabFrom,
        CommandId::ReopenAllClosedTabs,
        CommandId::ForgetClosedTabs,
        CommandId::CloseFolder,
        CommandId::TrustFolder,
        CommandId::Quit,
        CommandId::Undo,
        CommandId::Redo,
        CommandId::SelectAll,
        CommandId::GoToFile,
        CommandId::GoToLine,
        CommandId::GoToSymbol,
        CommandId::GoToSymbolInProject,
        CommandId::GoBack,
        CommandId::GoForward,
        CommandId::GoLastEdit,
        CommandId::NextChange,
        CommandId::PreviousChange,
        CommandId::ToggleBookmark,
        CommandId::NextBookmark,
        CommandId::PreviousBookmark,
        CommandId::ClearBookmarks,
        CommandId::Find,
        CommandId::Replace,
        CommandId::FindNext,
        CommandId::FindPrevious,
        CommandId::SelectNextOccurrence,
        CommandId::CursorUndo,
        CommandId::CursorRedo,
        CommandId::SubwordLeft,
        CommandId::SubwordRight,
        CommandId::SelectSubwordLeft,
        CommandId::SelectSubwordRight,
        CommandId::DeleteSubwordLeft,
        CommandId::DeleteSubwordRight,
        CommandId::DeleteToLineStart,
        CommandId::DeleteToLineEnd,
        CommandId::SelectAllOccurrences,
        CommandId::ExpandSelection,
        CommandId::ShrinkSelection,
        CommandId::AddCaretAbove,
        CommandId::AddCaretBelow,
        CommandId::ColumnSelectUp,
        CommandId::ColumnSelectDown,
        CommandId::ScrollLineUp,
        CommandId::ScrollLineDown,
        CommandId::RecenterCaret,
        CommandId::CaretInView,
        CommandId::PreviousParagraph,
        CommandId::NextParagraph,
        CommandId::SelectToPreviousParagraph,
        CommandId::SelectToNextParagraph,
        CommandId::SelectParagraph,
        CommandId::SelectLines,
        CommandId::MoveParagraphUp,
        CommandId::MoveParagraphDown,
        CommandId::DuplicateParagraph,
        CommandId::DeleteParagraph,
        CommandId::SortParagraphs,
        CommandId::SortParagraphsByLength,
        CommandId::ReverseParagraphs,
        CommandId::ShuffleParagraphs,
        CommandId::MergeParagraphs,
        CommandId::ScrollHalfPageUp,
        CommandId::ScrollHalfPageDown,
        CommandId::ColumnSelectLeft,
        CommandId::ColumnSelectRight,
        CommandId::CaretsAtLineEnds,
        CommandId::SingleCaret,
        CommandId::FindInProject,
        CommandId::ReplaceInProject,
        CommandId::ToggleComment,
        CommandId::DuplicateLine,
        CommandId::DuplicateSelection,
        CommandId::MoveLineUp,
        CommandId::MoveLineDown,
        CommandId::DeleteLine,
        CommandId::CopyLineUp,
        CommandId::CopyLineDown,
        CommandId::InsertLineBelow,
        CommandId::InsertLineAbove,
        CommandId::ToggleBlockComment,
        CommandId::GoToBracket,
        CommandId::SelectInsideBrackets,
        CommandId::GoToMatchingTag,
        CommandId::TitleCase,
        CommandId::SentenceCase,
        CommandId::SnakeCase,
        CommandId::CamelCase,
        CommandId::PascalCase,
        CommandId::KebabCase,
        CommandId::ConstantCase,
        CommandId::IndentWithSpaces,
        CommandId::IndentWithTabs,
        CommandId::EncodeSelection,
        CommandId::DecodeSelection,
        CommandId::EscapeString,
        CommandId::UnescapeString,
        CommandId::InsertValue,
        CommandId::Rewrap,
        CommandId::Calculate,
        CommandId::SumSelection,
        CommandId::ToggleQuotes,
        CommandId::StraightenQuotes,
        CommandId::RemoveBrackets,
        CommandId::WrapWithTag,
        CommandId::RemoveTag,
        CommandId::ToggleValue,
        CommandId::ConvertNumberBase,
        CommandId::AlignLines,
        CommandId::AlignColumns,
        CommandId::ShrinkColumns,
        CommandId::ToMarkdownTable,
        CommandId::MarkdownTableToCsv,
        CommandId::KeepMatchingLines,
        CommandId::DeleteMatchingLines,
        CommandId::SortLinesAscending,
        CommandId::SortLinesDescending,
        CommandId::UniqueLines,
        CommandId::RemoveBlankLines,
        CommandId::SortLinesByLength,
        CommandId::SortLinesByNumber,
        CommandId::SortWords,
        CommandId::SortLinesByColumn,
        CommandId::ReverseLines,
        CommandId::NumberLines,
        CommandId::ShuffleLines,
        CommandId::JoinLines,
        CommandId::SplitIntoLines,
        CommandId::Uppercase,
        CommandId::Lowercase,
        CommandId::SwapCase,
        CommandId::RemoveAccents,
        CommandId::ReverseText,
        CommandId::TransposeCharacters,
        CommandId::TransposeWords,
        CommandId::IncrementNumber,
        CommandId::DecrementNumber,
        CommandId::PasteFromHistory,
        CommandId::CopyAppend,
        CommandId::CutAppend,
        CommandId::CopyWithColors,
        CommandId::CopyAsMarkdown,
        CommandId::CopyRelativePath,
        CommandId::CopyPathAndLine,
        CommandId::ToggleMacroRecording,
        CommandId::PlayMacro,
        CommandId::KeepMacro,
        CommandId::ShowOwnCommands,
        CommandId::TrimTrailingWhitespace,
        CommandId::TrimFinalNewlines,
        CommandId::Fold,
        CommandId::Unfold,
        CommandId::FoldAll,
        CommandId::UnfoldAll,
        CommandId::FoldLevel1,
        CommandId::FoldLevel2,
        CommandId::FoldLevel3,
        CommandId::FoldLevel4,
        CommandId::FoldLevel5,
        CommandId::FoldLevel6,
        CommandId::FoldLevel7,
        CommandId::CommandPalette,
        CommandId::SplitEditor,
        CommandId::SplitEditorDown,
        CommandId::ToggleSplitOrientation,
        CommandId::FocusLeftSide,
        CommandId::FocusRightSide,
        CommandId::NextArea,
        CommandId::PreviousArea,
        CommandId::ToggleLeftSidebar,
        CommandId::ToggleRightSidebar,
        CommandId::ToggleBottomPanel,
        CommandId::ToggleTheme,
        CommandId::ZoomIn,
        CommandId::ZoomOut,
        CommandId::ZoomReset,
        CommandId::EditorZoomIn,
        CommandId::EditorZoomOut,
        CommandId::EditorZoomReset,
        CommandId::NextTab,
        CommandId::PreviousTab,
        CommandId::OpenSettings,
        CommandId::OpenSettingsFile,
        CommandId::ReloadSettings,
        CommandId::ShowExplorer,
        CommandId::ShowOutline,
        CommandId::AskAssistant,
        CommandId::EditWithAssistant,
        CommandId::FixWithAssistant,
        CommandId::AskAgent,
        CommandId::ToggleInlineSuggestions,
        CommandId::SuggestCode,
        CommandId::StartDebugging,
        CommandId::StopDebugging,
        CommandId::RestartDebugging,
        CommandId::PauseDebugging,
        CommandId::StepOver,
        CommandId::StepInto,
        CommandId::StepOut,
        CommandId::ToggleBreakpoint,
        CommandId::EditBreakpoint,
        CommandId::AttachDebugger,
        CommandId::RemoveAllBreakpoints,
        CommandId::ShowDebugger,
        CommandId::RefreshExplorer,
        CommandId::ShowGit,
        CommandId::GitCommit,
        CommandId::GitStageAll,
        CommandId::GitDiff,
        CommandId::ShowTimeline,
        CommandId::ShowAgentFiles,
        CommandId::ShowAiJournal,
        CommandId::ShowDependencies,
        CommandId::ExportSbom,
        CommandId::ShowRadar,
        CommandId::ShowGraph,
        CommandId::WhatMayBreak,
        CommandId::ShowMemory,
        CommandId::PinNote,
        CommandId::ShowPipeline,
        CommandId::ShowReviews,
        CommandId::ShowTeam,
        CommandId::ShowRegexLab,
        CommandId::SendHttpRequest,
        CommandId::ShowTours,
        CommandId::AddTourStep,
        CommandId::ShowObservatory,
        CommandId::ShowBuildFlow,
        CommandId::ShowBuildCenter,
        CommandId::ShowDevContainer,
        CommandId::ShowWorkflows,
        CommandId::ShowWorkspaces,
        CommandId::ShowKnowledgeMap,
        CommandId::ShowLogLens,
        CommandId::ShowDataViewer,
        CommandId::ShowEnvInspector,
        CommandId::ShowWorkJournal,
        CommandId::ShowCodePlayground,
        CommandId::ShowUnicodeGuard,
        CommandId::ShowTestRadar,
        CommandId::RunTestAtCaret,
        CommandId::MeasureTriedLines,
        CommandId::ShowColorStudio,
        CommandId::ShowChangelogWriter,
        CommandId::ShowRepoWeight,
        CommandId::ShowPortMonitor,
        CommandId::ShowDatabaseStudio,
        CommandId::ShowSecurityScanner,
        CommandId::ShowDecoder,
        CommandId::ShowWebSecurity,
        CommandId::ShowSecretHistory,
        CommandId::ShowThreatModel,
        CommandId::ShowSecurityLab,
        CommandId::ShowGameStudio,
        CommandId::ShowModelStudio,
        CommandId::ShowSecurityToolkit,
        CommandId::ExplainWithAi,
        CommandId::DocumentWithAi,
        CommandId::TestsWithAi,
        CommandId::OptimizeWithAi,
        CommandId::SimplifyWithAi,
        CommandId::ProofreadWithAi,
        CommandId::ToggleSpellCheck,
        CommandId::WriteCommitMessage,
        CommandId::ShowAiShell,
        CommandId::ShowAiReview,
        CommandId::ShowAiTranslate,
        CommandId::CompareModels,
        CommandId::ShowHotspots,
        CommandId::ShowProjectHealth,
        CommandId::UnderstandChange,
        CommandId::SearchByMeaning,
        CommandId::RevertChange,
        CommandId::StageChange,
        CommandId::GitRefresh,
        CommandId::GitSwitchBranch,
        CommandId::GitCreateBranch,
        CommandId::GitClone,
        CommandId::GitMergeBranch,
        CommandId::GitDeleteBranch,
        CommandId::GitFetch,
        CommandId::GitPull,
        CommandId::GitPush,
        CommandId::PublishOnline,
        CommandId::GitStash,
        CommandId::GitStashes,
        CommandId::ShowGitHistory,
        CommandId::CopyLineLink,
        CommandId::OpenLineLink,
        CommandId::CompareWithSaved,
        CommandId::CompareWithClipboard,
        CommandId::CompareWithFile,
        CommandId::OpenInHexViewer,
        CommandId::ShowExtensions,
        CommandId::InstallExtension,
        CommandId::ToggleNeovim,
        CommandId::ToggleTerminal,
        CommandId::NewTerminal,
        CommandId::SplitTerminal,
        CommandId::ChooseTerminalTheme,
        CommandId::TerminalOutputToEditor,
        CommandId::KillTerminal,
        CommandId::ClearTerminal,
        CommandId::RenameTerminal,
        CommandId::RunSelectionInTerminal,
        CommandId::RunTask,
        CommandId::RunBuildTask,
        CommandId::RunTestTask,
        CommandId::RerunLastTask,
        CommandId::ShowProjectTools,
        CommandId::ToggleReleaseProfile,
        CommandId::TriggerSuggest,
        CommandId::GoToDefinition,
        CommandId::PeekDefinition,
        CommandId::GoToTypeDefinition,
        CommandId::GoToImplementation,
        CommandId::FindReferences,
        CommandId::ShowIncomingCalls,
        CommandId::ShowOutgoingCalls,
        CommandId::ShowSupertypes,
        CommandId::ShowSubtypes,
        CommandId::OpenLink,
        CommandId::ToggleWordWrap,
        CommandId::ToggleReadOnly,
        CommandId::RenameSymbol,
        CommandId::CodeAction,
        CommandId::FormatDocument,
        CommandId::FormatSelection,
        CommandId::OrganizeImports,
        CommandId::JsonMinify,
        CommandId::CopyJsonPath,
        CommandId::JsonSortKeys,
        CommandId::ShowHover,
        CommandId::NextProblem,
        CommandId::PreviousProblem,
        CommandId::ShowProblems,
        CommandId::LanguageServerInfo,
        CommandId::RestartLanguageServer,
        CommandId::ToggleFocus,
        CommandId::MarkdownPreview,
        CommandId::MarkdownBold,
        CommandId::MarkdownItalic,
        CommandId::MarkdownStrikethrough,
        CommandId::MarkdownCode,
        CommandId::MarkdownLink,
        CommandId::MarkdownHeading,
        CommandId::MarkdownBulletList,
        CommandId::MarkdownNumberedList,
        CommandId::MarkdownTaskList,
        CommandId::MarkdownToggleTask,
        CommandId::MarkdownRenumberList,
        CommandId::MarkdownPromoteHeading,
        CommandId::MarkdownDemoteHeading,
        CommandId::MarkdownInsertFootnote,
        CommandId::MarkdownQuote,
        CommandId::MarkdownTable,
        CommandId::MarkdownTableInsertRow,
        CommandId::MarkdownTableInsertColumn,
        CommandId::MarkdownTableDeleteColumn,
        CommandId::MarkdownTableAlignColumn,
        CommandId::MarkdownTableMoveColumnLeft,
        CommandId::MarkdownTableMoveColumnRight,
        CommandId::MarkdownTableSortByColumn,
        CommandId::MarkdownTableOfContents,
        CommandId::ReopenWithEncoding,
        CommandId::SaveWithEncoding,
        CommandId::ChangeLineEnding,
        CommandId::LivePreview,
        CommandId::StopLivePreview,
        CommandId::TakeBreak,
        CommandId::ShowGuide,
        CommandId::ShowShortcuts,
        CommandId::ReportBug,
        CommandId::CheckForUpdates,
        CommandId::About,
    ];

    /// Whether the command opens a security tool, hidden with the
    /// `layout.security_tools` setting.
    pub fn is_security(self) -> bool {
        matches!(
            self,
            CommandId::ShowSecurityScanner
                | CommandId::ShowDecoder
                | CommandId::ShowWebSecurity
                | CommandId::ShowSecretHistory
                | CommandId::ShowThreatModel
                | CommandId::ShowSecurityLab
                | CommandId::ShowSecurityToolkit
        )
    }

    /// The stable identifier of the command, as written in the settings.
    pub fn id(self) -> &'static str {
        match self {
            CommandId::NewFile => "file.new",
            CommandId::NewFileFromSelection => "file.new_from_selection",
            CommandId::MoveSelectionToNewFile => "file.move_selection_to_new",
            CommandId::OpenFile => "file.open",
            CommandId::OpenFolder => "file.open_folder",
            CommandId::OpenOnlineProject => "online.open",
            CommandId::ShowOnlineProjects => "online.projects",
            CommandId::OnlineFolders => "online.folders",
            CommandId::OpenSshFolder => "ssh.open",
            CommandId::ShowSshFolder => "ssh.state",
            CommandId::OpenRecent => "file.open_recent",
            CommandId::Save => "file.save",
            CommandId::SaveAs => "file.save_as",
            CommandId::SaveWithoutFormatting => "file.save_without_formatting",
            CommandId::SaveAll => "file.save_all",
            CommandId::ToggleAutoSave => "file.toggle_auto_save",
            CommandId::RevertFile => "file.revert",
            CommandId::CloseTab => "file.close_tab",
            CommandId::CloseOtherTabs => "file.close_other_tabs",
            CommandId::CloseSavedTabs => "file.close_saved_tabs",
            CommandId::CloseAllTabs => "file.close_all_tabs",
            CommandId::CloseTabsToRight => "file.close_tabs_to_right",
            CommandId::CloseTabsToLeft => "file.close_tabs_to_left",
            CommandId::SortTabsByName => "file.sort_tabs_by_name",
            CommandId::SortTabsByFolder => "file.sort_tabs_by_folder",
            CommandId::SortTabsByType => "file.sort_tabs_by_type",
            CommandId::TogglePinTab => "file.toggle_pin_tab",
            CommandId::MoveTabLeft => "view.move_tab_left",
            CommandId::MoveTabRight => "view.move_tab_right",
            CommandId::GoToTab1 => "view.go_to_tab_1",
            CommandId::GoToTab2 => "view.go_to_tab_2",
            CommandId::GoToTab3 => "view.go_to_tab_3",
            CommandId::GoToTab4 => "view.go_to_tab_4",
            CommandId::GoToTab5 => "view.go_to_tab_5",
            CommandId::GoToTab6 => "view.go_to_tab_6",
            CommandId::GoToTab7 => "view.go_to_tab_7",
            CommandId::GoToTab8 => "view.go_to_tab_8",
            CommandId::GoToLastTab => "view.go_to_last_tab",
            CommandId::ReopenClosedTab => "file.reopen_closed_tab",
            CommandId::ReopenClosedTabFrom => "file.reopen_closed_tab_from",
            CommandId::ReopenAllClosedTabs => "file.reopen_all_closed_tabs",
            CommandId::ForgetClosedTabs => "file.forget_closed_tabs",
            CommandId::CloseFolder => "file.close_folder",
            CommandId::TrustFolder => "file.trust_folder",
            CommandId::Quit => "app.quit",
            CommandId::Undo => "edit.undo",
            CommandId::Redo => "edit.redo",
            CommandId::SelectAll => "edit.select_all",
            CommandId::GoToFile => "go.file",
            CommandId::GoToLine => "go.line",
            CommandId::GoToSymbol => "go.symbol",
            CommandId::GoToSymbolInProject => "go.project_symbol",
            CommandId::GoBack => "go.back",
            CommandId::GoForward => "go.forward",
            CommandId::GoLastEdit => "go.last_edit",
            CommandId::NextChange => "go.next_change",
            CommandId::PreviousChange => "go.previous_change",
            CommandId::ToggleBookmark => "go.toggle_bookmark",
            CommandId::NextBookmark => "go.next_bookmark",
            CommandId::PreviousBookmark => "go.previous_bookmark",
            CommandId::ClearBookmarks => "go.clear_bookmarks",
            CommandId::Find => "edit.find",
            CommandId::Replace => "edit.replace",
            CommandId::FindNext => "edit.find_next",
            CommandId::FindPrevious => "edit.find_previous",
            CommandId::SelectNextOccurrence => "edit.select_next",
            CommandId::CursorUndo => "edit.cursor_undo",
            CommandId::CursorRedo => "edit.cursor_redo",
            CommandId::SubwordLeft => "edit.subword_left",
            CommandId::SubwordRight => "edit.subword_right",
            CommandId::SelectSubwordLeft => "edit.select_subword_left",
            CommandId::SelectSubwordRight => "edit.select_subword_right",
            CommandId::DeleteSubwordLeft => "edit.delete_subword_left",
            CommandId::DeleteSubwordRight => "edit.delete_subword_right",
            CommandId::DeleteToLineStart => "edit.delete_to_line_start",
            CommandId::DeleteToLineEnd => "edit.delete_to_line_end",
            CommandId::SelectAllOccurrences => "edit.select_all_occurrences",
            CommandId::ExpandSelection => "edit.expand_selection",
            CommandId::ShrinkSelection => "edit.shrink_selection",
            CommandId::AddCaretAbove => "edit.add_caret_above",
            CommandId::AddCaretBelow => "edit.add_caret_below",
            CommandId::ColumnSelectUp => "edit.column_select_up",
            CommandId::ColumnSelectDown => "edit.column_select_down",
            CommandId::ScrollLineUp => "editor.scroll_line_up",
            CommandId::ScrollLineDown => "editor.scroll_line_down",
            CommandId::RecenterCaret => "editor.recenter",
            CommandId::CaretInView => "editor.caret_in_view",
            CommandId::PreviousParagraph => "go.previous_paragraph",
            CommandId::NextParagraph => "go.next_paragraph",
            CommandId::SelectToPreviousParagraph => "edit.select_to_previous_paragraph",
            CommandId::SelectToNextParagraph => "edit.select_to_next_paragraph",
            CommandId::SelectParagraph => "edit.select_paragraph",
            CommandId::SelectLines => "edit.select_lines",
            CommandId::MoveParagraphUp => "edit.move_paragraph_up",
            CommandId::MoveParagraphDown => "edit.move_paragraph_down",
            CommandId::DuplicateParagraph => "edit.duplicate_paragraph",
            CommandId::DeleteParagraph => "edit.delete_paragraph",
            CommandId::SortParagraphs => "edit.sort_paragraphs",
            CommandId::SortParagraphsByLength => "edit.sort_paragraphs_by_length",
            CommandId::ReverseParagraphs => "edit.reverse_paragraphs",
            CommandId::ShuffleParagraphs => "edit.shuffle_paragraphs",
            CommandId::MergeParagraphs => "edit.merge_paragraphs",
            CommandId::ScrollHalfPageUp => "editor.scroll_half_page_up",
            CommandId::ScrollHalfPageDown => "editor.scroll_half_page_down",
            CommandId::ColumnSelectLeft => "edit.column_select_left",
            CommandId::ColumnSelectRight => "edit.column_select_right",
            CommandId::CaretsAtLineEnds => "edit.carets_at_line_ends",
            CommandId::SingleCaret => "edit.single_caret",
            CommandId::FindInProject => "search.project",
            CommandId::ReplaceInProject => "search.replace_in_project",
            CommandId::ToggleComment => "edit.comment",
            CommandId::DuplicateLine => "edit.duplicate_line",
            CommandId::DuplicateSelection => "edit.duplicate_selection",
            CommandId::MoveLineUp => "edit.move_line_up",
            CommandId::MoveLineDown => "edit.move_line_down",
            CommandId::DeleteLine => "edit.delete_line",
            CommandId::CopyLineUp => "edit.copy_line_up",
            CommandId::CopyLineDown => "edit.copy_line_down",
            CommandId::InsertLineBelow => "edit.insert_line_below",
            CommandId::InsertLineAbove => "edit.insert_line_above",
            CommandId::ToggleBlockComment => "edit.block_comment",
            CommandId::GoToBracket => "go.bracket",
            CommandId::SelectInsideBrackets => "select.inside_brackets",
            CommandId::GoToMatchingTag => "go.matching_tag",
            CommandId::TitleCase => "edit.title_case",
            CommandId::SentenceCase => "edit.sentence_case",
            CommandId::SnakeCase => "edit.snake_case",
            CommandId::CamelCase => "edit.camel_case",
            CommandId::PascalCase => "edit.pascal_case",
            CommandId::KebabCase => "edit.kebab_case",
            CommandId::ConstantCase => "edit.constant_case",
            CommandId::IndentWithSpaces => "edit.indent_with_spaces",
            CommandId::IndentWithTabs => "edit.indent_with_tabs",
            CommandId::EncodeSelection => "edit.encode_selection",
            CommandId::DecodeSelection => "edit.decode_selection",
            CommandId::EscapeString => "edit.escape_string",
            CommandId::UnescapeString => "edit.unescape_string",
            CommandId::InsertValue => "edit.insert_value",
            CommandId::Rewrap => "edit.rewrap",
            CommandId::Calculate => "edit.calculate",
            CommandId::SumSelection => "edit.sum_selection",
            CommandId::ToggleQuotes => "edit.toggle_quotes",
            CommandId::StraightenQuotes => "edit.straighten_quotes",
            CommandId::RemoveBrackets => "edit.remove_brackets",
            CommandId::WrapWithTag => "edit.wrap_with_tag",
            CommandId::RemoveTag => "edit.remove_tag",
            CommandId::ToggleValue => "edit.toggle_value",
            CommandId::ConvertNumberBase => "edit.convert_number_base",
            CommandId::AlignLines => "edit.align",
            CommandId::AlignColumns => "edit.align_columns",
            CommandId::ShrinkColumns => "edit.shrink_columns",
            CommandId::ToMarkdownTable => "edit.to_markdown_table",
            CommandId::MarkdownTableToCsv => "edit.markdown_table_to_csv",
            CommandId::KeepMatchingLines => "edit.keep_matching_lines",
            CommandId::DeleteMatchingLines => "edit.delete_matching_lines",
            CommandId::SortLinesAscending => "edit.sort_lines",
            CommandId::SortLinesDescending => "edit.sort_lines_descending",
            CommandId::UniqueLines => "edit.unique_lines",
            CommandId::RemoveBlankLines => "edit.remove_blank_lines",
            CommandId::SortLinesByLength => "edit.sort_lines_by_length",
            CommandId::SortLinesByNumber => "edit.sort_lines_by_number",
            CommandId::SortWords => "edit.sort_words",
            CommandId::SortLinesByColumn => "edit.sort_lines_by_column",
            CommandId::ReverseLines => "edit.reverse_lines",
            CommandId::NumberLines => "edit.number_lines",
            CommandId::ShuffleLines => "edit.shuffle_lines",
            CommandId::JoinLines => "edit.join_lines",
            CommandId::SplitIntoLines => "edit.split_into_lines",
            CommandId::Uppercase => "edit.uppercase",
            CommandId::Lowercase => "edit.lowercase",
            CommandId::SwapCase => "edit.swap_case",
            CommandId::RemoveAccents => "edit.remove_accents",
            CommandId::ReverseText => "edit.reverse_text",
            CommandId::TransposeCharacters => "edit.transpose_characters",
            CommandId::TransposeWords => "edit.transpose_words",
            CommandId::IncrementNumber => "edit.increment_number",
            CommandId::DecrementNumber => "edit.decrement_number",
            CommandId::PasteFromHistory => "edit.paste_from_history",
            CommandId::CopyAppend => "edit.copy_append",
            CommandId::CutAppend => "edit.cut_append",
            CommandId::CopyWithColors => "edit.copy_with_colors",
            CommandId::CopyAsMarkdown => "edit.copy_as_markdown",
            CommandId::CopyRelativePath => "edit.copy_relative_path",
            CommandId::CopyPathAndLine => "edit.copy_path_and_line",
            CommandId::ToggleMacroRecording => "edit.toggle_macro_recording",
            CommandId::PlayMacro => "edit.play_macro",
            CommandId::KeepMacro => "edit.keep_macro",
            CommandId::ShowOwnCommands => "edit.own_commands",
            CommandId::TrimTrailingWhitespace => "edit.trim_trailing_whitespace",
            CommandId::TrimFinalNewlines => "edit.trim_final_newlines",
            CommandId::Fold => "editor.fold",
            CommandId::Unfold => "editor.unfold",
            CommandId::FoldAll => "editor.fold_all",
            CommandId::UnfoldAll => "editor.unfold_all",
            CommandId::FoldLevel1 => "editor.fold_level_1",
            CommandId::FoldLevel2 => "editor.fold_level_2",
            CommandId::FoldLevel3 => "editor.fold_level_3",
            CommandId::FoldLevel4 => "editor.fold_level_4",
            CommandId::FoldLevel5 => "editor.fold_level_5",
            CommandId::FoldLevel6 => "editor.fold_level_6",
            CommandId::FoldLevel7 => "editor.fold_level_7",
            CommandId::CommandPalette => "view.command_palette",
            CommandId::SplitEditor => "view.split_editor",
            CommandId::SplitEditorDown => "view.split_editor_down",
            CommandId::ToggleSplitOrientation => "view.toggle_split_orientation",
            CommandId::FocusLeftSide => "view.focus_left_side",
            CommandId::FocusRightSide => "view.focus_right_side",
            CommandId::NextArea => "view.next_area",
            CommandId::PreviousArea => "view.previous_area",
            CommandId::ToggleLeftSidebar => "view.toggle_left_sidebar",
            CommandId::ToggleRightSidebar => "view.toggle_right_sidebar",
            CommandId::ToggleBottomPanel => "view.toggle_bottom_panel",
            CommandId::ToggleTheme => "view.toggle_theme",
            CommandId::ZoomIn => "view.zoom_in",
            CommandId::ZoomOut => "view.zoom_out",
            CommandId::ZoomReset => "view.zoom_reset",
            CommandId::EditorZoomIn => "editor.zoom_in",
            CommandId::EditorZoomOut => "editor.zoom_out",
            CommandId::EditorZoomReset => "editor.zoom_reset",
            CommandId::NextTab => "view.next_tab",
            CommandId::PreviousTab => "view.previous_tab",
            CommandId::OpenSettings => "app.settings",
            CommandId::OpenSettingsFile => "app.settings_file",
            CommandId::ReloadSettings => "app.reload_settings",
            CommandId::ShowExplorer => "view.explorer",
            CommandId::ShowOutline => "view.outline",
            CommandId::AskAssistant => "assistant.ask",
            CommandId::EditWithAssistant => "assistant.edit",
            CommandId::FixWithAssistant => "assistant.fix",
            CommandId::AskAgent => "assistant.agent",
            CommandId::ToggleInlineSuggestions => "assistant.toggle_inline",
            CommandId::SuggestCode => "assistant.suggest",
            CommandId::StartDebugging => "debug.start",
            CommandId::StopDebugging => "debug.stop",
            CommandId::RestartDebugging => "debug.restart",
            CommandId::PauseDebugging => "debug.pause",
            CommandId::StepOver => "debug.step_over",
            CommandId::StepInto => "debug.step_into",
            CommandId::StepOut => "debug.step_out",
            CommandId::ToggleBreakpoint => "debug.toggle_breakpoint",
            CommandId::EditBreakpoint => "debug.edit_breakpoint",
            CommandId::AttachDebugger => "debug.attach",
            CommandId::RemoveAllBreakpoints => "debug.remove_breakpoints",
            CommandId::ShowDebugger => "debug.show",
            CommandId::RefreshExplorer => "explorer.refresh",
            CommandId::ShowGit => "git.show",
            CommandId::GitCommit => "git.commit",
            CommandId::GitStageAll => "git.stage_all",
            CommandId::GitDiff => "git.diff",
            CommandId::ShowTimeline => "file.timeline",
            CommandId::ShowAgentFiles => "file.agent-files",
            CommandId::ShowAiJournal => "ai.journal",
            CommandId::ShowDependencies => "project.dependencies",
            CommandId::ExportSbom => "project.export_sbom",
            CommandId::ShowRadar => "project.radar",
            CommandId::ShowGraph => "project.graph",
            CommandId::WhatMayBreak => "project.what_may_break",
            CommandId::ShowMemory => "project.memory",
            CommandId::PinNote => "memory.pin",
            CommandId::ShowPipeline => "project.pipeline",
            CommandId::ShowReviews => "project.reviews",
            CommandId::ShowTeam => "project.team",
            CommandId::ShowRegexLab => "tools.regex_lab",
            CommandId::SendHttpRequest => "http.send",
            CommandId::ShowTours => "tours.show",
            CommandId::AddTourStep => "tours.add_step",
            CommandId::ShowObservatory => "tools.observatory",
            CommandId::ShowBuildFlow => "tools.build_flow",
            CommandId::ShowBuildCenter => "tools.build_center",
            CommandId::ShowDevContainer => "tools.dev_container",
            CommandId::ShowWorkflows => "tools.workflows",
            CommandId::ShowWorkspaces => "tools.workspaces",
            CommandId::ShowKnowledgeMap => "tools.knowledge_map",
            CommandId::ShowLogLens => "tools.log_lens",
            CommandId::ShowDataViewer => "tools.data_viewer",
            CommandId::ShowEnvInspector => "tools.env_inspector",
            CommandId::ShowWorkJournal => "tools.work_journal",
            CommandId::ShowCodePlayground => "tools.code_playground",
            CommandId::ShowUnicodeGuard => "tools.unicode_guard",
            CommandId::ShowTestRadar => "tools.test_radar",
            CommandId::RunTestAtCaret => "tests.run_at_caret",
            CommandId::MeasureTriedLines => "tests.measure_lines",
            CommandId::ShowColorStudio => "tools.color_studio",
            CommandId::ShowChangelogWriter => "tools.changelog_writer",
            CommandId::ShowRepoWeight => "tools.repo_weight",
            CommandId::ShowPortMonitor => "tools.port_monitor",
            CommandId::ShowDatabaseStudio => "tools.database_studio",
            CommandId::ShowSecurityScanner => "tools.security_scanner",
            CommandId::ShowDecoder => "tools.decoder",
            CommandId::ShowWebSecurity => "tools.web_security",
            CommandId::ShowSecretHistory => "tools.secret_history",
            CommandId::ShowThreatModel => "tools.threat_model",
            CommandId::ShowSecurityLab => "tools.security_lab",
            CommandId::ShowGameStudio => "tools.game_studio",
            CommandId::ShowModelStudio => "tools.model_studio",
            CommandId::ShowSecurityToolkit => "tools.security_toolkit",
            CommandId::ExplainWithAi => "assistant.explain",
            CommandId::DocumentWithAi => "assistant.document",
            CommandId::TestsWithAi => "assistant.tests",
            CommandId::OptimizeWithAi => "assistant.optimize",
            CommandId::SimplifyWithAi => "assistant.simplify",
            CommandId::ProofreadWithAi => "ai.proofread",
            CommandId::ToggleSpellCheck => "editor.toggle_spell_check",
            CommandId::WriteCommitMessage => "git.ai_message",
            CommandId::ShowAiShell => "tools.ai_shell",
            CommandId::ShowAiReview => "tools.ai_review",
            CommandId::ShowAiTranslate => "tools.ai_translate",
            CommandId::CompareModels => "ai.compare_models",
            CommandId::ShowHotspots => "project.hotspots",
            CommandId::ShowProjectHealth => "project.health",
            CommandId::UnderstandChange => "git.understand_change",
            CommandId::SearchByMeaning => "project.search_by_meaning",
            CommandId::RevertChange => "git.revert_change",
            CommandId::StageChange => "git.stage_change",
            CommandId::GitRefresh => "git.refresh",
            CommandId::GitSwitchBranch => "git.switch_branch",
            CommandId::GitCreateBranch => "git.create_branch",
            CommandId::GitClone => "git.clone",
            CommandId::GitMergeBranch => "git.merge_branch",
            CommandId::GitDeleteBranch => "git.delete_branch",
            CommandId::GitFetch => "git.fetch",
            CommandId::GitPull => "git.pull",
            CommandId::GitPush => "git.push",
            CommandId::PublishOnline => "online.publish",
            CommandId::GitStash => "git.stash",
            CommandId::GitStashes => "git.stashes",
            CommandId::ShowGitHistory => "git.history",
            CommandId::CopyLineLink => "git.copy_line_link",
            CommandId::OpenLineLink => "git.open_line_link",
            CommandId::CompareWithSaved => "file.compare_saved",
            CommandId::CompareWithClipboard => "file.compare_clipboard",
            CommandId::CompareWithFile => "file.compare_file",
            CommandId::OpenInHexViewer => "file.hex",
            CommandId::ShowExtensions => "extensions.show",
            CommandId::InstallExtension => "extensions.install_folder",
            CommandId::ToggleNeovim => "view.neovim",
            CommandId::ToggleTerminal => "terminal.toggle",
            CommandId::NewTerminal => "terminal.new",
            CommandId::SplitTerminal => "terminal.split",
            CommandId::ChooseTerminalTheme => "terminal.theme",
            CommandId::TerminalOutputToEditor => "terminal.output_to_editor",
            CommandId::KillTerminal => "terminal.kill",
            CommandId::ClearTerminal => "terminal.clear",
            CommandId::RenameTerminal => "terminal.rename",
            CommandId::RunSelectionInTerminal => "terminal.run_selection",
            CommandId::RunTask => "tasks.run",
            CommandId::RunBuildTask => "tasks.build",
            CommandId::RunTestTask => "tasks.test",
            CommandId::RerunLastTask => "tasks.rerun",
            CommandId::ShowProjectTools => "tasks.tools",
            CommandId::ToggleReleaseProfile => "tasks.profile",
            CommandId::TriggerSuggest => "editor.suggest",
            CommandId::GoToDefinition => "editor.definition",
            CommandId::PeekDefinition => "editor.peek_definition",
            CommandId::GoToTypeDefinition => "editor.type_definition",
            CommandId::GoToImplementation => "editor.implementation",
            CommandId::FindReferences => "editor.references",
            CommandId::ShowIncomingCalls => "editor.incoming_calls",
            CommandId::ShowOutgoingCalls => "editor.outgoing_calls",
            CommandId::ShowSupertypes => "editor.supertypes",
            CommandId::ShowSubtypes => "editor.subtypes",
            CommandId::OpenLink => "editor.open_link",
            CommandId::ToggleWordWrap => "editor.word_wrap",
            CommandId::ToggleReadOnly => "editor.read_only",
            CommandId::RenameSymbol => "editor.rename",
            CommandId::CodeAction => "editor.code_action",
            CommandId::FormatDocument => "editor.format",
            CommandId::FormatSelection => "editor.format_selection",
            CommandId::OrganizeImports => "editor.organize_imports",
            CommandId::JsonMinify => "json.minify",
            CommandId::CopyJsonPath => "json.copy_path",
            CommandId::JsonSortKeys => "json.sort_keys",
            CommandId::ShowHover => "editor.hover",
            CommandId::NextProblem => "editor.next_problem",
            CommandId::PreviousProblem => "editor.previous_problem",
            CommandId::ShowProblems => "view.problems",
            CommandId::LanguageServerInfo => "lsp.info",
            CommandId::RestartLanguageServer => "lsp.restart",
            CommandId::ToggleFocus => "view.focus",
            CommandId::MarkdownPreview => "view.markdown_preview",
            CommandId::MarkdownBold => "markdown.bold",
            CommandId::MarkdownItalic => "markdown.italic",
            CommandId::MarkdownStrikethrough => "markdown.strikethrough",
            CommandId::MarkdownCode => "markdown.code",
            CommandId::MarkdownLink => "markdown.link",
            CommandId::MarkdownHeading => "markdown.heading",
            CommandId::MarkdownBulletList => "markdown.bullet_list",
            CommandId::MarkdownNumberedList => "markdown.numbered_list",
            CommandId::MarkdownTaskList => "markdown.task_list",
            CommandId::MarkdownToggleTask => "markdown.toggle_task",
            CommandId::MarkdownRenumberList => "markdown.renumber_list",
            CommandId::MarkdownPromoteHeading => "markdown.promote_heading",
            CommandId::MarkdownDemoteHeading => "markdown.demote_heading",
            CommandId::MarkdownInsertFootnote => "markdown.insert_footnote",
            CommandId::MarkdownQuote => "markdown.quote",
            CommandId::MarkdownTable => "markdown.table",
            CommandId::MarkdownTableInsertRow => "markdown.table_insert_row",
            CommandId::MarkdownTableInsertColumn => "markdown.table_insert_column",
            CommandId::MarkdownTableDeleteColumn => "markdown.table_delete_column",
            CommandId::MarkdownTableAlignColumn => "markdown.table_align_column",
            CommandId::MarkdownTableMoveColumnLeft => "markdown.table_move_column_left",
            CommandId::MarkdownTableMoveColumnRight => "markdown.table_move_column_right",
            CommandId::MarkdownTableSortByColumn => "markdown.table_sort_by_column",
            CommandId::MarkdownTableOfContents => "markdown.toc",
            CommandId::ReopenWithEncoding => "files.reopen_with_encoding",
            CommandId::SaveWithEncoding => "files.save_with_encoding",
            CommandId::ChangeLineEnding => "files.change_line_ending",
            CommandId::LivePreview => "view.live_preview",
            CommandId::StopLivePreview => "view.stop_live_preview",
            CommandId::TakeBreak => "comfort.break",
            CommandId::ShowGuide => "help.guide",
            CommandId::ShowShortcuts => "help.shortcuts",
            CommandId::ReportBug => "help.report_bug",
            CommandId::CheckForUpdates => "help.check_for_updates",
            CommandId::About => "app.about",
        }
    }

    /// The shortcut a command has when the settings give it none.
    ///
    /// `Mod` is Command on macOS and Control elsewhere.
    pub fn default_shortcut(self) -> Option<&'static str> {
        Some(match self {
            CommandId::NewFile => "Mod+N",
            CommandId::OpenFile => "Mod+O",
            CommandId::OpenFolder => "Mod+Shift+O",
            CommandId::OpenRecent => "Mod+Shift+Alt+O",
            CommandId::Save => "Mod+S",
            CommandId::SaveAs => "Mod+Shift+S",
            CommandId::SaveAll => "Mod+Alt+S",
            CommandId::CloseTab => "Mod+W",
            CommandId::ReopenClosedTab => "Mod+Shift+T",
            CommandId::Quit => "Mod+Q",
            CommandId::Undo => "Mod+Z",
            CommandId::Redo => "Mod+Shift+Z",
            CommandId::SelectAll => "Mod+A",
            CommandId::GoToFile => "Mod+P",
            CommandId::GoToLine => "Ctrl+G",
            CommandId::GoToSymbol => "Mod+R",
            CommandId::GoToSymbolInProject => "Mod+T",
            // On a Mac, Option+arrow moves by word: Control+minus, as Xcode.
            CommandId::GoBack if cfg!(target_os = "macos") => "Ctrl+Minus",
            CommandId::GoBack => "Alt+Left",
            CommandId::GoForward if cfg!(target_os = "macos") => "Ctrl+Shift+Minus",
            CommandId::GoForward => "Alt+Right",
            CommandId::GoLastEdit => "Mod+Shift+Backspace",
            CommandId::Find => "Mod+F",
            CommandId::Replace => "Mod+Alt+F",
            CommandId::FindNext => "F3",
            CommandId::FindPrevious => "Shift+F3",
            CommandId::SelectNextOccurrence => "Mod+D",
            CommandId::CursorUndo => "Mod+U",
            CommandId::CursorRedo => "Mod+Shift+U",
            CommandId::SubwordLeft => "Ctrl+Alt+Left",
            CommandId::SubwordRight => "Ctrl+Alt+Right",
            CommandId::DeleteSubwordLeft => "Ctrl+Alt+Backspace",
            CommandId::DeleteToLineEnd => "Mod+Shift+Delete",
            CommandId::FindInProject => "Mod+Shift+F",
            CommandId::ReplaceInProject => "Mod+Shift+H",
            CommandId::ToggleComment => "Mod+Slash",
            CommandId::DuplicateLine => "Mod+Shift+D",
            CommandId::MoveLineUp => "Alt+Up",
            CommandId::MoveLineDown => "Alt+Down",
            CommandId::DeleteLine => "Mod+Shift+K",
            CommandId::CopyLineUp => "Alt+Shift+Up",
            CommandId::CopyLineDown => "Alt+Shift+Down",
            CommandId::InsertLineBelow => "Mod+Enter",
            CommandId::InsertLineAbove => "Mod+Shift+Enter",
            CommandId::ToggleBlockComment => "Alt+Shift+A",
            CommandId::GoToBracket => "Mod+Shift+Backslash",
            CommandId::CommandPalette => "Mod+Shift+P",
            CommandId::ToggleLeftSidebar => "Mod+B",
            CommandId::ToggleRightSidebar => "Mod+Alt+B",
            CommandId::ToggleBottomPanel => "Mod+J",
            CommandId::ToggleTheme => "Mod+K",
            CommandId::ZoomIn => "Mod+Plus",
            CommandId::ZoomOut => "Mod+Minus",
            CommandId::ZoomReset => "Mod+0",
            CommandId::NextTab => "Ctrl+Tab",
            CommandId::PreviousTab => "Ctrl+Shift+Tab",
            CommandId::MoveTabLeft => "Ctrl+Shift+PageUp",
            CommandId::MoveTabRight => "Ctrl+Shift+PageDown",
            CommandId::GoToTab1 if cfg!(target_os = "macos") => "Ctrl+1",
            CommandId::GoToTab1 => "Alt+1",
            CommandId::GoToTab2 if cfg!(target_os = "macos") => "Ctrl+2",
            CommandId::GoToTab2 => "Alt+2",
            CommandId::GoToTab3 if cfg!(target_os = "macos") => "Ctrl+3",
            CommandId::GoToTab3 => "Alt+3",
            CommandId::GoToTab4 if cfg!(target_os = "macos") => "Ctrl+4",
            CommandId::GoToTab4 => "Alt+4",
            CommandId::GoToTab5 if cfg!(target_os = "macos") => "Ctrl+5",
            CommandId::GoToTab5 => "Alt+5",
            CommandId::GoToTab6 if cfg!(target_os = "macos") => "Ctrl+6",
            CommandId::GoToTab6 => "Alt+6",
            CommandId::GoToTab7 if cfg!(target_os = "macos") => "Ctrl+7",
            CommandId::GoToTab7 => "Alt+7",
            CommandId::GoToTab8 if cfg!(target_os = "macos") => "Ctrl+8",
            CommandId::GoToTab8 => "Alt+8",
            CommandId::GoToLastTab if cfg!(target_os = "macos") => "Ctrl+9",
            CommandId::GoToLastTab => "Alt+9",
            CommandId::OpenSettings => "Mod+Comma",
            CommandId::ShowExplorer => "Mod+Shift+E",
            CommandId::ToggleFocus => "Mod+Alt+Z",
            CommandId::ToggleNeovim => "Mod+Alt+N",
            CommandId::ShowTimeline => "Mod+Alt+T",
            CommandId::ShowDependencies => "Mod+Alt+G",
            CommandId::ShowRadar => "Mod+Alt+R",
            CommandId::SendHttpRequest => "Mod+Alt+Enter",
            CommandId::ShowTours => "Mod+Alt+O",
            CommandId::AddTourStep => "Mod+Alt+J",
            CommandId::ShowObservatory => "Mod+Alt+E",
            CommandId::ShowBuildFlow => "Mod+Alt+U",
            CommandId::ShowWorkspaces => "Mod+Alt+W",
            CommandId::ShowKnowledgeMap => "Mod+Alt+H",
            CommandId::ShowLogLens => "Mod+Alt+L",
            CommandId::ShowDataViewer => "Mod+Alt+D",
            CommandId::ShowEnvInspector => "Mod+Alt+V",
            CommandId::ShowWorkJournal => "Mod+Alt+A",
            CommandId::ShowCodePlayground => "Mod+Alt+X",
            CommandId::ShowUnicodeGuard => "Mod+Alt+I",
            CommandId::ShowTestRadar => "Mod+Alt+Q",
            CommandId::ShowColorStudio => "Mod+Alt+C",
            CommandId::ShowChangelogWriter => "Mod+Alt+Y",
            CommandId::ShowGraph => "Mod+Alt+P",
            CommandId::WhatMayBreak => "Alt+Shift+F12",
            CommandId::ShowMemory => "Mod+Alt+M",
            CommandId::PinNote => "Mod+Alt+K",
            CommandId::MarkdownPreview => "Mod+Shift+V",
            CommandId::SplitEditor => "Mod+Backslash",
            CommandId::SplitEditorDown => "Mod+Alt+Backslash",
            // Alt+\ writes a character on a Mac.
            CommandId::SuggestCode if cfg!(target_os = "macos") => "Ctrl+Backslash",
            CommandId::SuggestCode => "Alt+Backslash",
            CommandId::AskAssistant => "Mod+L",
            CommandId::EditWithAssistant => "Mod+Shift+I",
            CommandId::StartDebugging => "F5",
            CommandId::StopDebugging => "Shift+F5",
            CommandId::RestartDebugging => "Mod+Shift+F5",
            CommandId::PauseDebugging => "F6",
            CommandId::StepOver => "F10",
            CommandId::StepInto => "F11",
            CommandId::StepOut => "Shift+F11",
            CommandId::ToggleBreakpoint => "F9",
            CommandId::FocusLeftSide => "Mod+1",
            CommandId::FocusRightSide => "Mod+2",
            CommandId::NextArea => "Mod+F6",
            CommandId::PreviousArea => "Mod+Shift+F6",
            CommandId::Fold if cfg!(target_os = "macos") => "Mod+Alt+OpenBracket",
            CommandId::Fold => "Mod+Shift+OpenBracket",
            CommandId::Unfold if cfg!(target_os = "macos") => "Mod+Alt+CloseBracket",
            CommandId::Unfold => "Mod+Shift+CloseBracket",
            CommandId::SelectAllOccurrences => "Mod+Shift+L",
            // On a Mac, Alt+Shift+arrows select words.
            CommandId::ExpandSelection if cfg!(target_os = "macos") => "Mod+Ctrl+Shift+Right",
            CommandId::ShrinkSelection if cfg!(target_os = "macos") => "Mod+Ctrl+Shift+Left",
            CommandId::ExpandSelection => "Alt+Shift+Right",
            CommandId::ShrinkSelection => "Alt+Shift+Left",
            CommandId::AddCaretAbove => "Mod+Alt+Up",
            CommandId::AddCaretBelow => "Mod+Alt+Down",
            CommandId::ColumnSelectUp => "Mod+Shift+Alt+Up",
            CommandId::ColumnSelectDown => "Mod+Shift+Alt+Down",
            CommandId::ScrollLineUp => "Ctrl+Up",
            CommandId::ScrollLineDown => "Ctrl+Down",
            CommandId::RecenterCaret => "Alt+L",
            CommandId::CaretInView => "Alt+Shift+L",
            CommandId::PreviousParagraph => "Alt+OpenBracket",
            CommandId::NextParagraph => "Alt+CloseBracket",
            CommandId::SelectToPreviousParagraph => "Alt+Shift+OpenBracket",
            CommandId::SelectToNextParagraph => "Alt+Shift+CloseBracket",
            CommandId::ScrollHalfPageUp => "Alt+PageUp",
            CommandId::ScrollHalfPageDown => "Alt+PageDown",
            CommandId::SelectParagraph => "Alt+P",
            CommandId::MoveParagraphUp => "Ctrl+Shift+Up",
            CommandId::MoveParagraphDown => "Ctrl+Shift+Down",
            CommandId::ColumnSelectLeft => "Mod+Shift+Alt+Left",
            CommandId::ColumnSelectRight => "Mod+Shift+Alt+Right",
            CommandId::CaretsAtLineEnds => "Shift+Alt+I",
            CommandId::IncrementNumber => "Mod+Alt+Equals",
            CommandId::DecrementNumber => "Mod+Alt+Minus",
            CommandId::PasteFromHistory => "Mod+Shift+Alt+V",
            CommandId::ToggleMacroRecording => "Mod+Shift+Alt+R",
            CommandId::PlayMacro => "Mod+Shift+Alt+P",
            CommandId::NextChange => "Alt+F5",
            CommandId::PreviousChange => "Alt+Shift+F5",
            CommandId::ToggleBookmark => "Mod+F2",
            CommandId::NextBookmark => "Shift+F2",
            CommandId::PreviousBookmark => "Mod+Shift+F2",
            CommandId::ShowGit => "Mod+Shift+G",
            CommandId::ToggleTerminal => "Ctrl+Backtick",
            CommandId::NewTerminal => "Ctrl+Shift+Backtick",
            CommandId::SplitTerminal => "Mod+Shift+5",
            CommandId::RunBuildTask => "Mod+Shift+B",
            CommandId::TriggerSuggest => "Ctrl+Space",
            CommandId::GoToDefinition => "F12",
            CommandId::PeekDefinition => "Alt+F12",
            CommandId::GoToImplementation => "Mod+F12",
            CommandId::FindReferences => "Shift+F12",
            CommandId::ShowIncomingCalls => "Shift+Alt+H",
            CommandId::ToggleWordWrap => "Alt+Z",
            CommandId::Rewrap => "Alt+Q",
            CommandId::ToggleQuotes => "Alt+Shift+Q",
            CommandId::RenameSymbol => "F2",
            CommandId::CodeAction => "Mod+Period",
            CommandId::FormatDocument => "Shift+Alt+F",
            CommandId::OrganizeImports => "Shift+Alt+O",
            CommandId::ShowHover => "Mod+I",
            CommandId::NextProblem => "F8",
            CommandId::PreviousProblem => "Shift+F8",
            CommandId::ShowProblems => "Mod+Shift+M",
            CommandId::ShowGuide => "F1",
            _ => return None,
        })
    }
}

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// The identifier names no command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownCommand(pub String);

impl fmt::Display for UnknownCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown command `{}`", self.0)
    }
}

impl std::error::Error for UnknownCommand {}

impl FromStr for CommandId {
    type Err = UnknownCommand;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        CommandId::ALL
            .into_iter()
            .find(|c| c.id() == s)
            .ok_or_else(|| UnknownCommand(s.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn identifiers_are_unique_and_read_back() {
        let mut seen = HashSet::new();
        for c in CommandId::ALL {
            assert!(seen.insert(c.id()), "{} twice", c.id());
            assert_eq!(c.id().parse::<CommandId>(), Ok(c));
        }
        assert!("file.nope".parse::<CommandId>().is_err());
    }

    #[test]
    fn default_shortcuts_are_valid_and_unique() {
        let mut seen = HashSet::new();
        for c in CommandId::ALL {
            if let Some(s) = c.default_shortcut() {
                let parsed: crate::Shortcut = s.parse().expect(s);
                assert!(seen.insert(parsed), "{s} twice");
            }
        }
    }
}
