//! What the command palette lists, for each of its uses.

use super::*;
use vyron_filesystem::tasks::USER_FILE;

/// The lines found, and what to say when there is none.
type Found = (Vec<Item>, Option<String>);

/// The lines of the palette, for its mode and its query.
pub(super) fn palette_items(
    wb: &mut Workbench,
    state: &mut PaletteState,
    t: &'static Strings,
) -> Found {
    match state.mode {
        Mode::Commands => command_items(wb, state, t),
        Mode::Line => line_items(wb, state, t),
        Mode::Tasks => task_items(wb, state, t),
        Mode::Symbols => symbol_items(wb, state, t),
        Mode::ProjectSymbols => project_symbol_items(wb, state, t),
        Mode::Actions => action_items(wb, state, t),
        Mode::Branches | Mode::MergeBranch | Mode::DeleteBranch => branch_items(wb, state, t),
        Mode::EncodingAction => encoding_action_items(t),
        Mode::ReopenEncoding | Mode::SaveEncoding => encoding_items(wb, state, t),
        Mode::LineEnding => line_ending_items(wb, t),
        Mode::InsertValue => value_items(state, t),
        Mode::EncodeAs => encode_as_items(state),
        Mode::Attach => program_items(wb, state, t),
        Mode::Recent => recent_items(wb, state, t),
        Mode::Closed => closed_items(wb, state, t),
        Mode::Clipboard => clipboard_items(wb, state, t),
        Mode::Stash => stash_items(state, t),
        Mode::Stashes => stashes_items(wb, state, t),
        Mode::NewBranch => new_branch_items(state, t),
        Mode::Files | Mode::CompareWith => file_items(wb, state, t),
    }
}

fn command_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    // The commands of VYRON and those of the extensions, together,
    // the latter found by the name of their extension too.
    let added = wb.app.extensions.commands(wb.config.settings.locale());
    enum Of<'a> {
        Vyron(CommandId),
        Person(&'a vyron_settings::OwnCommand),
        Extension(&'a crate::extensions::ExtCommand),
    }
    let mut all: Vec<(String, Of<'_>)> = CommandId::ALL
        .iter()
        .filter(|c| wb.config.settings.layout.security_tools || !c.is_security())
        .map(|c| (t.command(*c).to_owned(), Of::Vyron(*c)))
        .collect();
    // Nothing typed: the commands chosen lately come first.
    let used = if state.query.trim().is_empty() {
        wb.used_commands()
    } else {
        Vec::new()
    };
    let rank = |of: &Of<'_>| match of {
        Of::Vyron(c) => used.iter().position(|u| u == c).unwrap_or(usize::MAX),
        _ => usize::MAX,
    };
    all.sort_by_key(|(_, of)| rank(of));
    let own = &wb.config.settings.commands;
    all.extend(own.iter().map(|c| (c.name.clone(), Of::Person(c))));
    let added = added.iter();
    all.extend(added.map(|c| (format!("{}: {}", c.name, c.title), Of::Extension(c))));
    let english = Locale::En.strings();
    let abroad = |c: CommandId| (!std::ptr::eq(english, t)).then(|| english.command(c));
    let items = crate::palette::filter_named(&state.query, &all, |(title, of)| {
        let foreign = match of {
            Of::Vyron(c) => abroad(*c),
            _ => None,
        };
        (title.as_str(), foreign)
    })
    .into_iter()
    .map(|(_, of)| match of {
        Of::Person(own) => Item {
            category: format!("{}:", t.command(CommandId::ShowOwnCommands)),
            name: own.name.clone(),
            detail: String::new(),
            keys: (own.keys.parse::<vyron_core::Shortcut>().ok())
                .map(|keys| keys.label(cfg!(target_os = "macos"))),
            choice: Choice::Own(own.name.clone()),
        },
        Of::Extension(c) => Item {
            category: format!("{}:", c.name),
            name: c.title.clone(),
            detail: String::new(),
            keys: None,
            choice: Choice::Extension(c.extension.clone(), c.command.clone()),
        },
        &Of::Vyron(c) => Item {
            category: format!("{}:", category_of(c, t)),
            name: t.command(c).to_owned(),
            detail: if used.contains(&c) {
                t.recently_used.to_owned()
            } else {
                String::new()
            },
            keys: wb.config.keymap.label(c).map(str::to_owned),
            choice: Choice::Command(c),
        },
    })
    .collect();
    (items, None)
}

fn line_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let lines = wb
        .active_document()
        .map_or(1, |d| d.buffer.rope().len_lines());
    let Some((line, column)) = crate::palette::parse_line(&state.query) else {
        return (Vec::new(), Some(fill(t.line_hint, &[&lines])));
    };
    let line = line.min(lines);
    let item = Item {
        category: String::new(),
        name: fill(t.go_to_line, &[&line]),
        detail: column.map(|c| format!(":{c}")).unwrap_or_default(),
        keys: None,
        choice: Choice::Line(line - 1, column.map_or(0, |c| c - 1)),
    };
    (vec![item], None)
}

fn task_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    // As they run: in Release when the project is built so.
    let list = wb.running.tasks.list.iter().map(|t| wb.in_profile(t));
    let list: Vec<Task> = list.collect();
    let titles: Vec<(usize, String)> = list.iter().map(Task::title).enumerate().collect();
    let items = filter(&state.query, &titles, |(_, title)| title.as_str())
        .into_iter()
        .map(|&(i, _)| Item {
            category: format!("{}:", list[i].source.label().unwrap_or(t.tasks_yours)),
            name: match list[i].place() {
                Some(place) => format!("{} ({place})", list[i].name),
                None => list[i].name.clone(),
            },
            detail: list[i].commands().collect::<Vec<_>>().join(" && "),
            keys: None,
            choice: Choice::Task(i),
        })
        .chain(wb.tasks_away().then(|| Item {
            category: String::new(),
            name: format!("{} {USER_FILE}", t.oa_download),
            detail: wb.online_download_ends_undo().unwrap_or_default().into(),
            keys: None,
            choice: Choice::Download(USER_FILE),
        }))
        .collect();
    (items, None)
}

fn symbol_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let doc = wb.active_document().map(|d| d.id);
    let Some(symbols) = wb
        .language
        .lsp
        .symbols
        .as_ref()
        .filter(|s| Some(s.doc) == doc)
    else {
        return (Vec::new(), None);
    };
    let Some(list) = &symbols.list else {
        return (Vec::new(), Some(t.symbols_loading.to_owned()));
    };
    if list.is_empty() {
        return (Vec::new(), Some(t.symbols_none.to_owned()));
    }
    // In the order of the file, indented, until something is typed.
    let tree = state.query.trim().is_empty();
    let indexed: Vec<_> = list.iter().enumerate().collect();
    let items = filter(&state.query, &indexed, |(_, s)| s.name.as_str())
        .into_iter()
        .map(|&(i, s)| {
            let kind = (s.kind as usize)
                .checked_sub(1)
                .and_then(|k| t.symbol_kinds.get(k))
                .copied()
                .unwrap_or_default();
            let indent = if tree {
                "    ".repeat(s.depth)
            } else {
                String::new()
            };
            let mut detail = format!(":{}", s.at.line + 1);
            if !tree && !s.container.is_empty() {
                detail = format!("{}  {detail}", s.container);
            }
            Item {
                category: if kind.is_empty() {
                    String::new()
                } else {
                    format!("{indent}{kind}:")
                },
                name: s.name.clone(),
                detail,
                keys: None,
                choice: Choice::Symbol(i),
            }
        })
        .collect();
    (items, None)
}

fn project_symbol_items(wb: &mut Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let query = state.query.trim().to_owned();
    wb.lsp_project_symbols_ask(&query);
    let Some(p) = &wb.language.lsp.project_symbols else {
        return (Vec::new(), None);
    };
    if query.is_empty() && p.list.is_empty() {
        return (Vec::new(), Some(t.project_symbols_type.to_owned()));
    }
    if p.answered.is_none() {
        return (Vec::new(), Some(t.symbols_loading.to_owned()));
    }
    if p.list.is_empty() {
        return (Vec::new(), Some(t.project_symbols_none.to_owned()));
    }
    let root = wb.tree().map(|t| t.root().to_path_buf());
    let items = p
        .list
        .iter()
        .enumerate()
        .take(200)
        .map(|(i, s)| {
            let kind = (s.kind as usize)
                .checked_sub(1)
                .and_then(|k| t.symbol_kinds.get(k))
                .copied()
                .unwrap_or_default();
            let file = vyron_core::paths::shown(&s.path, root.as_deref());
            let mut detail = format!("{file}:{}", s.at.line + 1);
            if !s.container.is_empty() {
                detail = format!("{}  {detail}", s.container);
            }
            Item {
                category: if kind.is_empty() {
                    String::new()
                } else {
                    format!("{kind}:")
                },
                name: s.name.clone(),
                detail,
                keys: None,
                choice: Choice::ProjectSymbol(i),
            }
        })
        .collect();
    (items, None)
}

fn action_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let doc = wb.active_document().map(|d| d.id);
    let Some(actions) = wb
        .language
        .lsp
        .actions
        .as_ref()
        .filter(|a| Some(a.doc) == doc)
    else {
        return (Vec::new(), None);
    };
    let Some(list) = &actions.list else {
        return (Vec::new(), Some(t.actions_loading.to_owned()));
    };
    if list.is_empty() {
        return (Vec::new(), Some(t.actions_none.to_owned()));
    }
    let indexed: Vec<_> = list.iter().enumerate().collect();
    let items = filter(&state.query, &indexed, |(_, a)| a.title.as_str())
        .into_iter()
        .map(|&(i, a)| {
            let family = a.kind.split('.').next().unwrap_or_default();
            let kind = match family {
                "quickfix" => t.action_kinds[0],
                "refactor" => t.action_kinds[1],
                "source" => t.action_kinds[2],
                _ => t.action_kinds[3],
            };
            Item {
                category: format!("{kind}:"),
                name: a.title.clone(),
                detail: if a.preferred {
                    "★".into()
                } else {
                    String::new()
                },
                keys: None,
                choice: Choice::Action(i),
            }
        })
        .collect();
    (items, None)
}

fn branch_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    if wb.git_reads("branches") {
        return (Vec::new(), Some(t.git_reading.to_owned()));
    }
    let list = &wb.git.state.branches;
    let switches = state.mode == Mode::Branches;
    let indexed = list.iter().enumerate();
    let indexed: Vec<_> = indexed
        .filter(|(_, b)| switches || crate::branches::can_take(state.mode, b))
        .collect();
    let mut items: Vec<Item> = filter(&state.query, &indexed, |(_, b)| b.name.as_str())
        .into_iter()
        .map(|&(i, b)| Item {
            category: format!("{}:", t.branch_kinds[usize::from(b.remote)]),
            name: b.name.clone(),
            detail: if b.current {
                t.branch_current.to_owned()
            } else {
                b.upstream.clone().unwrap_or_default()
            },
            keys: None,
            choice: Choice::Branch(i),
        })
        .collect();
    // A name that is no branch yet: it can be made.
    let name = state.query.trim();
    if switches && vyron_git::valid_branch_name(name) && !list.iter().any(|b| b.name == name) {
        items.push(Item {
            category: "+".into(),
            name: fill(t.branch_create_named, &[&name]),
            detail: String::new(),
            keys: None,
            choice: Choice::NewBranch(name.to_owned()),
        });
    }
    (items, None)
}

fn encoding_action_items(t: &'static Strings) -> Found {
    let items = [CommandId::ReopenWithEncoding, CommandId::SaveWithEncoding]
        .into_iter()
        .map(|c| Item {
            category: String::new(),
            name: t.command(c).trim_end_matches('…').to_owned(),
            detail: String::new(),
            keys: None,
            choice: Choice::Command(c),
        })
        .collect();
    (items, None)
}

fn encoding_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let save = state.mode == Mode::SaveEncoding;
    let current = wb.active_document().map(|d| d.encoding);
    let guess = (!save).then_some(wb.files.encoding_guess).flatten();
    let all: Vec<(vyron_filesystem::Encoding, String)> = vyron_filesystem::Encoding::all()
        .into_iter()
        .map(|e| (e, e.to_string()))
        .collect();
    let mut items: Vec<Item> = filter(&state.query, &all, |(_, name)| name.as_str())
        .into_iter()
        .map(|(e, name)| {
            let mut detail = crate::encodings::region(*e, t).to_owned();
            if Some(*e) == current {
                detail = format!("{detail} · {}", t.enc_current);
            }
            if Some(*e) == guess && guess != current {
                detail = format!("{detail} · {}", t.enc_guessed);
            }
            Item {
                category: String::new(),
                name: name.clone(),
                detail,
                keys: None,
                choice: Choice::Encoding(*e, save),
            }
        })
        .collect();
    // The guess first, when it is not the encoding already used.
    if state.query.trim().is_empty()
        && let Some(g) = guess.filter(|g| Some(*g) != current)
        && let Some(at) = items
            .iter()
            .position(|i| i.choice == Choice::Encoding(g, false))
    {
        let item = items.remove(at);
        items.insert(0, item);
    }
    (items, None)
}

fn line_ending_items(wb: &Workbench, t: &'static Strings) -> Found {
    let current = wb.active_document().map(|d| d.line_ending);
    let items = [
        vyron_filesystem::LineEnding::Lf,
        vyron_filesystem::LineEnding::Crlf,
    ]
    .into_iter()
    .map(|e| Item {
        category: String::new(),
        name: e.to_string(),
        detail: if Some(e) == current {
            format!("{} · {}", crate::encodings::systems(e), t.enc_current)
        } else {
            crate::encodings::systems(e).to_owned()
        },
        keys: None,
        choice: Choice::LineEnding(e),
    })
    .collect();
    (items, None)
}

fn value_items(state: &PaletteState, t: &'static Strings) -> Found {
    use crate::insert_value::Value;
    let now = crate::insert_value::now();
    let all: Vec<(Value, String)> = Value::ALL
        .into_iter()
        .map(|v| (v, v.name(t).to_owned()))
        .collect();
    let items = filter(&state.query, &all, |(_, name)| name.as_str())
        .into_iter()
        .map(|(v, name)| Item {
            category: String::new(),
            name: name.clone(),
            detail: v.shown(&now),
            keys: None,
            choice: Choice::InsertValue(*v),
        })
        .collect();
    (items, None)
}

fn encode_as_items(state: &PaletteState) -> Found {
    let all: Vec<(vyron_security::decoder::Step, String)> = vyron_security::decoder::Step::ALL
        .into_iter()
        .map(|s| (s, s.name().to_owned()))
        .collect();
    let items = filter(&state.query, &all, |(_, name)| name.as_str())
        .into_iter()
        .map(|(step, name)| Item {
            category: String::new(),
            name: name.clone(),
            detail: vyron_security::decoder::encode(*step, "Nora <é>"),
            keys: None,
            choice: Choice::EncodeAs(*step),
        })
        .collect();
    (items, None)
}

fn recent_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    // The folders, then the files (those shown aside).
    let shown_now = wb.active_document().and_then(|d| d.path.clone());
    let folders = wb.recent_folders().to_vec();
    let files: Vec<PathBuf> = wb
        .recent_files()
        .iter()
        .filter(|f| Some(*f) != shown_now.as_ref())
        .cloned()
        .collect();
    if folders.is_empty() && files.is_empty() {
        return (Vec::new(), Some(t.no_recent.to_owned()));
    }
    let named = |path: &PathBuf, folder: bool| {
        let (name, parent) = wb.shown_names(path);
        (name, parent, path.clone(), folder)
    };
    let shown: Vec<(String, String, PathBuf, bool)> = folders
        .iter()
        .map(|f| named(f, true))
        .chain(files.iter().map(|f| named(f, false)))
        .collect();
    let mut items: Vec<Item> = filter(&state.query, &shown, |(name, ..)| name.as_str())
        .into_iter()
        .map(|(name, parent, path, folder)| Item {
            category: if *folder {
                format!("{}:", t.recent_folder)
            } else {
                format!("{}:", t.recent_file)
            },
            name: name.clone(),
            detail: parent.clone(),
            keys: None,
            choice: if *folder {
                Choice::Folder(path.clone())
            } else {
                Choice::File(path.clone())
            },
        })
        .collect();
    if state.query.is_empty() {
        items.push(Item {
            category: String::new(),
            name: t.forget_recent.to_owned(),
            detail: String::new(),
            keys: None,
            choice: Choice::ForgetRecent,
        });
    }
    (items, None)
}

fn closed_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let tabs: Vec<(String, String, PathBuf)> = wb
        .closed_tabs()
        .into_iter()
        .map(|tab| {
            let (name, parent) = wb.shown_names(&tab.path);
            (name, parent, tab.path.clone())
        })
        .collect();
    if tabs.is_empty() {
        return (Vec::new(), Some(t.no_closed.to_owned()));
    }
    let items = filter(&state.query, &tabs, |(name, ..)| name.as_str())
        .into_iter()
        .map(|(name, parent, path)| Item {
            category: String::new(),
            name: name.clone(),
            detail: parent.clone(),
            keys: None,
            choice: Choice::Closed(path.clone()),
        })
        .collect();
    (items, None)
}

fn program_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    let Some(list) = &wb.running.programs.list else {
        return (Vec::new(), Some(t.dbg_attach_reading.to_owned()));
    };
    if list.is_empty() {
        return (Vec::new(), Some(t.dbg_attach_none.to_owned()));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let items = (wb.running.programs.found(&state.query))
        .into_iter()
        .map(|program| {
            let since = i64::try_from(now.saturating_sub(program.started)).unwrap_or(0);
            let since = vyron_panel::ago(t, since);
            Item {
                category: match (&program.target.there, program.here) {
                    (Some(_), _) => t.dbg_attach_there.to_owned(),
                    (None, true) => t.dbg_attach_here.to_owned(),
                    (None, false) => String::new(),
                },
                name: program.name.clone(),
                detail: format!("{} · {since} · {}", program.target.pid, program.command),
                keys: None,
                choice: Choice::Attach(program.target.pid, program.target.there.is_some()),
            }
        })
        .collect();
    (items, None)
}

fn clipboard_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    if wb.editing.clipboard.is_empty() {
        return (Vec::new(), Some(t.clipboard_empty.to_owned()));
    }
    let shown: Vec<(usize, String, usize)> = wb
        .editing
        .clipboard
        .items()
        .enumerate()
        .map(|(i, text)| {
            let (first, lines) = crate::clipboard::preview(text);
            (i, first, lines)
        })
        .collect();
    let mut items: Vec<Item> = filter(&state.query, &shown, |(_, first, _)| first.as_str())
        .into_iter()
        .map(|(i, first, lines)| Item {
            category: format!("{}", i + 1),
            name: first.clone(),
            detail: if *lines > 1 {
                fill(t.clipboard_lines, &[lines])
            } else {
                String::new()
            },
            keys: None,
            choice: Choice::Clip(*i),
        })
        .collect();
    if state.query.trim().is_empty() {
        items.push(Item {
            category: "×".into(),
            name: t.clipboard_clear.to_owned(),
            detail: String::new(),
            keys: None,
            choice: Choice::ClearClipboard,
        });
    }
    (items, None)
}

fn stash_items(state: &PaletteState, t: &'static Strings) -> Found {
    let name = state.query.trim();
    let what = if name.is_empty() {
        t.git_stash_unnamed.to_owned()
    } else {
        fill(t.git_stash_named, &[&name])
    };
    let items = [(t.git_stash_all, true), (t.git_stash_tracked, false)]
        .into_iter()
        .map(|(detail, untracked)| Item {
            category: icons::ARCHIVE.into(),
            name: what.clone(),
            detail: detail.to_owned(),
            keys: None,
            choice: Choice::Stash(name.to_owned(), untracked),
        })
        .collect();
    (items, None)
}

fn stashes_items(wb: &Workbench, state: &PaletteState, t: &'static Strings) -> Found {
    if wb.git_reads("stashes") {
        return (Vec::new(), Some(t.git_reading.to_owned()));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let list: Vec<(usize, &vyron_git::Stash)> = wb.git.state.stashes.iter().enumerate().collect();
    let items = filter(&state.query, &list, |(_, s)| s.message.as_str())
        .into_iter()
        .map(|&(i, s)| {
            let mut detail = crate::git::ago(t, now - s.time);
            if let Some(b) = &s.branch {
                detail = format!("{b} · {detail}");
            }
            Item {
                category: format!("{i}"),
                name: s.message.clone(),
                detail,
                keys: None,
                choice: Choice::StashPop(i),
            }
        })
        .collect();
    (items, None)
}

fn new_branch_items(state: &PaletteState, t: &'static Strings) -> Found {
    let name = state.query.trim();
    if name.is_empty() {
        return (Vec::new(), None);
    }
    if !vyron_git::valid_branch_name(name) {
        return (Vec::new(), Some(t.branch_bad_name.to_owned()));
    }
    let item = Item {
        category: "+".into(),
        name: fill(t.branch_create_named, &[&name]),
        detail: String::new(),
        keys: None,
        choice: Choice::NewBranch(name.to_owned()),
    };
    (vec![item], None)
}

fn file_items(wb: &mut Workbench, state: &mut PaletteState, t: &'static Strings) -> Found {
    let Some(root) = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
        return (Vec::new(), Some(t.files_no_folder.to_owned()));
    };
    let Some((here, away, turn)) = wb.go_to_files() else {
        return (Vec::new(), Some(t.files_loading.to_owned()));
    };
    // Nothing is compared with a file that is not here; it can be gone to.
    let away = match state.mode {
        Mode::Files => away,
        _ => Default::default(),
    };
    let found = state.find_files([&here, &away], turn, &wb.repaint);
    let best = (state.found_files.as_ref()).map_or_else(Vec::new, |found| found.2.clone());
    if !found && best.is_empty() {
        return (Vec::new(), Some(t.files_loading.to_owned()));
    }
    let items = best
        .into_iter()
        .filter_map(|i| {
            let online = i.checked_sub(here.len());
            let rel = online.map_or_else(|| here.get(i), |i| away.get(i))?;
            Some((rel, online.is_some()))
        })
        .map(|(rel, online)| {
            let (dir, name) = match rel.rfind('/') {
                Some(k) => (rel[..k].to_owned(), rel[k + 1..].to_owned()),
                None => (String::new(), rel.clone()),
            };
            Item {
                category: String::new(),
                name,
                detail: dir,
                keys: None,
                choice: match online {
                    true => Choice::Online(root.join(rel)),
                    false => Choice::File(root.join(rel)),
                },
            }
        })
        .collect();
    (items, None)
}
