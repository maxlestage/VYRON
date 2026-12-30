//! What others count on does not change by accident: the names the parts of
//! VYRON share, what an extension is given, and the files VYRON writes, which
//! an older or a newer VYRON reads. Each is a contract, with a version and a
//! page in `docs/architecture/api-contracts.md`.
//!
//! This test reads the shape of each in the sources, and compares it with the
//! one kept beside it, in `contracts/<name>.txt`.
//!
//! It failed on your change?
//!
//! 1. Give the contract its new version in the page, in its row and in the
//!    list of what changed. What was only added is a new minor version: 1.0,
//!    then 1.1. What was changed or removed is a new major one: 2.0, and the
//!    number in the code (`VERSION`, `FORMAT`) goes with it.
//! 2. `VYRON_CONTRACTS=keep cargo test -p vyron-core --test contracts` keeps
//!    the new shape. It refuses while the version is not the right one.
//!
//! It reads declarations: another meaning under the same name is not seen. It
//! finds what was forgotten, not what somebody hides.

// This one never looks for a word.
#[allow(dead_code)]
mod reading;

use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syn::visit::Visit;

/// Where the contracts are written down.
const PAGE: &str = "docs/architecture/api-contracts.md";

/// How the shape of a contract is read.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// What the crate gives to the others.
    Public,
    /// The types written to a file, or read from it.
    Kept,
    /// The same, and the limits set to who counts on them.
    Limits,
    /// The same as `Kept`, and the names of a file written by hand.
    ByHand,
    /// The texts of the constants, even private: the table of a base, the
    /// words written in it.
    Words,
}

/// Where the number of the code is, which the major version follows.
enum Number {
    /// There is none: only the page has it.
    Page,
    /// A constant, in a file.
    Constant(&'static str, &'static str),
    /// The version of the interface of the extensions, minor and all.
    Extensions,
}

struct Contract {
    name: &'static str,
    number: Number,
    /// Files, or folders, under `crates/`.
    places: &'static [(&'static str, Look)],
}

const CONTRACTS: &[Contract] = &[
    Contract {
        name: "platform-names",
        number: Number::Page,
        places: &[("vyron-platform-core/src/", Look::Public)],
    },
    Contract {
        name: "platform-events",
        number: Number::Page,
        places: &[("vyron-event-bus/src/", Look::Public)],
    },
    Contract {
        name: "extension-api",
        number: Number::Extensions,
        places: &[
            ("vyron-extension-sdk/src/", Look::Public),
            ("vyron-extensions/src/manifest.rs", Look::Kept),
            ("vyron-extensions/src/panel.rs", Look::Limits),
            ("vyron-extensions/src/service.rs", Look::Limits),
            ("vyron-extensions/src/sandbox.rs", Look::Limits),
            ("vyron-extensions/src/go.rs", Look::Limits),
        ],
    },
    Contract {
        name: "extension-catalog",
        number: Number::Constant("vyron-extensions/src/online.rs", "FORMAT"),
        places: &[
            ("vyron-extensions/src/online.rs", Look::Kept),
            ("vyron-extensions/src/publish.rs", Look::Kept),
        ],
    },
    Contract {
        name: "extension-choices",
        number: Number::Constant("vyron-extensions/src/kept.rs", "VERSION"),
        places: &[
            ("vyron-extensions/src/library.rs", Look::Kept),
            ("vyron-extensions/src/kept.rs", Look::ByHand),
        ],
    },
    Contract {
        name: "extension-signature",
        number: Number::Constant("vyron-extensions/src/signature.rs", "FORMAT"),
        places: &[("vyron-extensions/src/signature.rs", Look::Kept)],
    },
    Contract {
        name: "extension-data",
        number: Number::Page,
        places: &[("vyron-extensions/src/storage.rs", Look::Kept)],
    },
    Contract {
        name: "extension-uses",
        number: Number::Page,
        places: &[("vyron-extensions/src/used.rs", Look::Kept)],
    },
    Contract {
        name: "update",
        number: Number::Constant("vyron-update/src/lib.rs", "FORMAT"),
        places: &[("vyron-update/src/lib.rs", Look::Kept)],
    },
    Contract {
        name: "settings",
        number: Number::Page,
        places: &[("vyron-settings/src/settings.rs", Look::Kept)],
    },
    Contract {
        name: "theme",
        number: Number::Page,
        places: &[("vyron-settings/src/theme.rs", Look::Kept)],
    },
    Contract {
        name: "project-tasks",
        number: Number::Page,
        places: &[("vyron-filesystem/src/tasks.rs", Look::Kept)],
    },
    Contract {
        name: "project-architecture",
        number: Number::Constant("vyron-understand/src/rules.rs", "FORMAT"),
        places: &[("vyron-understand/src/rules.rs", Look::Kept)],
    },
    Contract {
        name: "project-workflows",
        number: Number::Constant("vyron-workflow/src/file.rs", "FORMAT"),
        places: &[("vyron-workflow/src/file.rs", Look::Kept)],
    },
    Contract {
        name: "workflow-history",
        number: Number::Constant("vyron-workflow/src/history.rs", "VERSION"),
        places: &[("vyron-workflow/src/history.rs", Look::Kept)],
    },
    Contract {
        name: "kept-artifacts",
        number: Number::Constant("vyron-artifacts/src/version.rs", "VERSION"),
        places: &[
            ("vyron-artifacts/src/version.rs", Look::Kept),
            ("vyron-artifacts/src/origin.rs", Look::Kept),
            ("vyron-artifacts/src/shelf.rs", Look::Kept),
        ],
    },
    Contract {
        name: "workflows-alone",
        number: Number::Constant("vyron-workflow/src/alone.rs", "VERSION"),
        places: &[("vyron-workflow/src/alone.rs", Look::Kept)],
    },
    Contract {
        name: "deliveries",
        number: Number::Constant("vyron-workflow/src/delivery.rs", "VERSION"),
        places: &[("vyron-workflow/src/delivery.rs", Look::Kept)],
    },
    Contract {
        name: "project-memory",
        number: Number::Page,
        places: &[("vyron-understand/src/memory.rs", Look::Kept)],
    },
    Contract {
        name: "state",
        number: Number::Constant("vyron-settings/src/state.rs", "VERSION"),
        places: &[("vyron-settings/src/state.rs", Look::ByHand)],
    },
    Contract {
        name: "api-keys",
        number: Number::Constant("vyron-settings/src/keys.rs", "VERSION"),
        places: &[("vyron-settings/src/keys.rs", Look::ByHand)],
    },
    Contract {
        name: "refused-folders",
        number: Number::Page,
        places: &[("vyron-ui/src/trust.rs", Look::ByHand)],
    },
    Contract {
        name: "unsaved-texts",
        number: Number::Page,
        places: &[("vyron-ui/src/hot_exit.rs", Look::ByHand)],
    },
    Contract {
        name: "conversations",
        number: Number::Constant("vyron-panels/src/talk.rs", "VERSION"),
        places: &[("vyron-panels/src/talk.rs", Look::Kept)],
    },
    Contract {
        name: "ai-journal",
        number: Number::Constant("vyron-journal/src/book.rs", "VERSION"),
        places: &[
            ("vyron-journal/src/book.rs", Look::Words),
            ("vyron-journal/src/entry.rs", Look::Words),
        ],
    },
    Contract {
        name: "server-api",
        number: Number::Constant("vyron-collaboration/src/wire.rs", "VERSION"),
        places: &[
            ("vyron-collaboration/src/wire.rs", Look::Kept),
            ("vyron-collaboration/src/proof.rs", Look::Words),
        ],
    },
    Contract {
        name: "team-place",
        number: Number::Constant("vyron-settings/src/team.rs", "VERSION"),
        places: &[("vyron-settings/src/team.rs", Look::ByHand)],
    },
    Contract {
        name: "server-base",
        number: Number::Constant("vyron-server/src/store.rs", "VERSION"),
        places: &[("vyron-server/src/store.rs", Look::Words)],
    },
    Contract {
        name: "server-settings",
        number: Number::Page,
        places: &[("vyron-server/src/settings.rs", Look::Kept)],
    },
    Contract {
        name: "worker-settings",
        number: Number::Page,
        places: &[("vyron-worker/src/settings.rs", Look::Kept)],
    },
    Contract {
        name: "debug-arguments",
        number: Number::Page,
        places: &[("vyron-panels/src/debug_launch.rs", Look::Kept)],
    },
    Contract {
        name: "known-projects",
        number: Number::Constant("vyron-filesystem/src/projects.rs", "VERSION"),
        places: &[
            ("vyron-filesystem/src/projects.rs", Look::Kept),
            ("vyron-filesystem/src/projects/", Look::Kept),
        ],
    },
    Contract {
        name: "kept-copies",
        number: Number::Constant("vyron-filesystem/src/copies.rs", "VERSION"),
        places: &[("vyron-filesystem/src/copies.rs", Look::Kept)],
    },
    Contract {
        name: "online-project",
        number: Number::Constant("vyron-git/src/online/copy.rs", "VERSION"),
        places: &[
            ("vyron-git/src/online/copy.rs", Look::Kept),
            ("vyron-git/src/online/parts.rs", Look::Kept),
            ("vyron-git/src/online/address.rs", Look::Kept),
            ("vyron-git/src/online/take.rs", Look::Kept),
            ("vyron-forge/src/kind.rs", Look::Kept),
        ],
    },
    Contract {
        name: "remote-copy",
        number: Number::Constant("vyron-ssh/src/mirror.rs", "VERSION"),
        places: &[
            ("vyron-ssh/src/mirror.rs", Look::Kept),
            ("vyron-ssh/src/mirror/send.rs", Look::Kept),
        ],
    },
    Contract {
        name: "project-history",
        number: Number::Page,
        places: &[
            ("vyron-understand/src/journal.rs", Look::Kept),
            ("vyron-understand/src/health_days.rs", Look::Kept),
            ("vyron-understand/src/health.rs", Look::Kept),
            ("vyron-understand/src/test_radar.rs", Look::Kept),
            ("vyron-understand/src/covered.rs", Look::Kept),
            ("vyron-understand/src/builds.rs", Look::Kept),
            ("vyron-understand/src/speeds.rs", Look::Kept),
            ("vyron-understand/src/test_radar/shots.rs", Look::Kept),
            ("vyron-understand/src/last_check.rs", Look::Kept),
            ("vyron-deps/src/lib.rs", Look::Kept),
        ],
    },
];

/// The other files that read or write something, and why they hold no
/// contract of VYRON.
const OTHERS: &[(&str, &str)] = &[
    ("vyron-acp/src/lines.rs", "a protocol written by others"),
    (
        "vyron-agent/src/lend.rs",
        "read by the same program, and gone with the work of the agent",
    ),
    (
        "vyron-agent/src/semantic.rs",
        "made again when it is not known",
    ),
    (
        "vyron-core/src/i18n.rs",
        "the texts, built into the program",
    ),
    ("vyron-extensions/src/api.rs", "the version itself"),
    ("vyron-forge/src/azure.rs", "what a site answers"),
    (
        "vyron-settings/src/terminal_theme.rs",
        "the palettes, built into the program",
    ),
    ("vyron-forge/src/bitbucket.rs", "what a site answers"),
    ("vyron-forge/src/bitbucket_server.rs", "what a site answers"),
    ("vyron-forge/src/gitea.rs", "what a site answers"),
    ("vyron-forge/src/github.rs", "what a site answers"),
    ("vyron-forge/src/gitlab.rs", "what a site answers"),
    ("vyron-forge/src/lfs.rs", "a protocol written by others"),
    ("vyron-forge/src/releases/github.rs", "what a site answers"),
    ("vyron-forge/src/releases/gitlab.rs", "what a site answers"),
    ("vyron-forge/src/reviews/github.rs", "what a site answers"),
    ("vyron-forge/src/reviews/gitlab.rs", "what a site answers"),
    ("vyron-forge/src/runs/gitea.rs", "what a site answers"),
    ("vyron-forge/src/runs/github.rs", "what a site answers"),
    ("vyron-forge/src/runs/gitlab.rs", "what a site answers"),
    ("vyron-ui/src/spell.rs", "a word on each line"),
    (
        "vyron-understand/src/brief.rs",
        "a part of what lend.rs writes for the same program",
    ),
    ("vyron-understand/src/build_flow.rs", "what Cargo writes"),
    (
        "vyron-understand/src/costs/time.rs",
        "a format written by others",
    ),
    (
        "vyron-understand/src/lines.rs",
        "how files are written, not what",
    ),
    (
        "vyron-understand/src/tours.rs",
        "a format written by others",
    ),
    (
        "vyron-ui/src/talk.rs",
        "writes the contract `conversations`, whose shape is in vyron-panels",
    ),
];

/// Types of a file of a contract that read what others write.
const READ_ONLY: &[(&str, &str, &str)] = &[
    (
        "vyron-filesystem/src/tasks.rs",
        "Package",
        "the package.json of the project",
    ),
    ("vyron-forge/src/kind.rs", "Said", "what a site answers"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The code of something, on one line: a space only between two words.
fn line(code: &impl ToTokens) -> String {
    let text = code.to_token_stream().to_string();
    let mut out = String::new();
    for word in text.split_whitespace() {
        let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if joins(out.chars().last()) && joins(word.chars().next()) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Whether an attribute makes it a thing of the tests.
fn of_tests(attributes: &[syn::Attribute]) -> bool {
    let of = |text: String| text.contains("(test") && !text.contains("not(test");
    attributes
        .iter()
        .any(|a| a.path().is_ident("cfg") && of(line(a)))
}

/// Those that change how it is written: `rename`, `default`…
fn serde(attributes: &[syn::Attribute]) -> String {
    let all = attributes.iter().filter(|a| a.path().is_ident("serde"));
    all.map(|a| format!(" {}", line(a))).collect()
}

fn derives(attributes: &[syn::Attribute]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for a in attributes.iter().filter(|a| a.path().is_ident("derive")) {
        a.parse_nested_meta(|m| {
            out.extend(m.path.segments.last().map(|s| s.ident.to_string()));
            Ok(())
        })
        .unwrap();
    }
    out
}

fn is_public(visibility: &syn::Visibility) -> bool {
    matches!(visibility, syn::Visibility::Public(_))
}

/// What a file says of its contract, a line for each thing: nothing is lost
/// when one is moved, one more line when one is added.
struct Shape {
    look: Look,
    /// Types left out.
    without: Vec<&'static str>,
    lines: BTreeSet<String>,
}

impl Shape {
    fn add(&mut self, text: String) {
        self.lines.insert(text);
    }

    fn type_of(
        &mut self,
        name: &syn::Ident,
        visibility: &syn::Visibility,
        a: &[syn::Attribute],
    ) -> bool {
        let derived = derives(a);
        let kept = ["Serialize", "Deserialize"]
            .iter()
            .any(|d| derived.contains(*d));
        let shown = match self.look {
            Look::Public => is_public(visibility),
            _ => kept,
        };
        if !shown || self.without.iter().any(|w| name == w) {
            return false;
        }
        if self.look == Look::Public {
            for derived in derived {
                self.add(format!("{name}: {derived}"));
            }
        }
        true
    }

    fn fields(&mut self, name: &str, fields: &syn::Fields) {
        for (i, field) in fields.iter().enumerate() {
            if self.look == Look::Public && !is_public(&field.vis) {
                self.add(format!("{name} has private fields"));
                continue;
            }
            let of = field
                .ident
                .as_ref()
                .map_or(i.to_string(), ToString::to_string);
            let (kind, serde) = (line(&field.ty), serde(&field.attrs));
            self.add(format!("{name}.{of}: {kind}{serde}"));
        }
    }
}

impl<'a> Visit<'a> for Shape {
    fn visit_item(&mut self, item: &'a syn::Item) {
        let attributes: &[syn::Attribute] = match item {
            syn::Item::Mod(i) => &i.attrs,
            syn::Item::Fn(i) => &i.attrs,
            syn::Item::Impl(i) => &i.attrs,
            syn::Item::Struct(i) => &i.attrs,
            syn::Item::Enum(i) => &i.attrs,
            syn::Item::Const(i) => &i.attrs,
            _ => &[],
        };
        if !of_tests(attributes) {
            syn::visit::visit_item(self, item);
        }
    }

    fn visit_item_struct(&mut self, item: &'a syn::ItemStruct) {
        if self.type_of(&item.ident, &item.vis, &item.attrs) {
            let name = item.ident.to_string();
            let (generics, serde) = (line(&item.generics), serde(&item.attrs));
            self.add(format!("struct {name}{generics}{serde}"));
            self.fields(&name, &item.fields);
        }
    }

    fn visit_item_enum(&mut self, item: &'a syn::ItemEnum) {
        if self.type_of(&item.ident, &item.vis, &item.attrs) {
            let name = &item.ident;
            let (generics, serde_of) = (line(&item.generics), serde(&item.attrs));
            self.add(format!("enum {name}{generics}{serde_of}"));
            for variant in &item.variants {
                let (fields, serde) = (line(&variant.fields), serde(&variant.attrs));
                self.add(format!("{name}::{} {fields}{serde}", variant.ident));
            }
        }
    }

    fn visit_item_const(&mut self, item: &'a syn::ItemConst) {
        // Elsewhere, a name of a file or an address counts, not a limit.
        let counts = matches!(self.look, Look::Public | Look::Limits)
            || ["&str", "&[u8]"].contains(&line(&item.ty).as_str());
        let (kind, is) = (line(&item.ty), line(&item.expr));
        let counts = match self.look {
            Look::Words => is.contains('"'),
            _ => counts && is_public(&item.vis),
        };
        if counts {
            self.add(format!("const {}:{kind}={is}", item.ident));
        }
    }

    fn visit_item_type(&mut self, item: &'a syn::ItemType) {
        if self.look == Look::Public && is_public(&item.vis) {
            let (name, generics, is) = (&item.ident, line(&item.generics), line(&item.ty));
            self.add(format!("type {name}{generics} = {is}"));
        }
    }

    fn visit_item_use(&mut self, item: &'a syn::ItemUse) {
        if self.look == Look::Public && is_public(&item.vis) {
            self.add(line(item));
        }
    }

    fn visit_item_trait(&mut self, item: &'a syn::ItemTrait) {
        if self.look == Look::Public && is_public(&item.vis) {
            for part in &item.items {
                let part = match part {
                    syn::TraitItem::Fn(f) => line(&f.sig),
                    other => line(other),
                };
                self.add(format!("trait {}: {part}", item.ident));
            }
        }
    }

    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        if self.look == Look::Public && is_public(&item.vis) {
            self.add(line(&item.sig));
        }
        // A type written to a file may be in the function that writes it.
        syn::visit::visit_item_fn(self, item);
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        let of = line(&item.self_ty);
        if self.look == Look::Public {
            if let Some((asked, _)) = &item.trait_ {
                self.add(format!("{of}: {}", line(asked)));
            }
            for part in &item.items {
                match part {
                    syn::ImplItem::Fn(f) if is_public(&f.vis) && !of_tests(&f.attrs) => {
                        self.add(format!("{of}: {}", line(&f.sig)));
                    }
                    syn::ImplItem::Const(c) if is_public(&c.vis) => {
                        self.add(format!("{of}::{} = {}", c.ident, line(&c.expr)));
                    }
                    _ => {}
                }
            }
        }
        syn::visit::visit_item_impl(self, item);
    }

    /// What a module asks of VYRON.
    fn visit_item_foreign_mod(&mut self, item: &'a syn::ItemForeignMod) {
        for part in &item.items {
            if let syn::ForeignItem::Fn(f) = part {
                let named = f.attrs.iter().find(|a| a.path().is_ident("link_name"));
                let named = named.map(line).unwrap_or_default();
                self.add(format!("import {named} {}", line(&f.sig)));
            }
        }
    }

    /// What a module gives to VYRON is written by a macro.
    fn visit_item_macro(&mut self, item: &'a syn::ItemMacro) {
        let given = item.attrs.iter().any(|a| a.path().is_ident("macro_export"));
        if let (Look::Public, true, Some(name)) = (self.look, given, &item.ident) {
            self.add(format!("macro {name} {}", line(&item.mac.tokens)));
        }
    }

    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        let asks = ["get", "remove", "insert", "contains_key"];
        if self.look == Look::ByHand
            && asks.iter().any(|a| call.method == a)
            && let Some(syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(key),
                ..
            })) = call.args.first()
        {
            self.add(format!("the name \"{}\"", key.value()));
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_index(&mut self, at: &'a syn::ExprIndex) {
        if self.look == Look::ByHand
            && let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(key),
                ..
            }) = &*at.index
        {
            self.add(format!("the name \"{}\"", key.value()));
        }
        syn::visit::visit_expr_index(self, at);
    }

    fn visit_macro(&mut self, of: &'a syn::Macro) {
        if self.look == Look::ByHand && of.path.segments.last().is_some_and(|s| s.ident == "json") {
            let text = of.tokens.to_string();
            for (before, after) in text
                .split('"')
                .zip(text.split('"').skip(1))
                .skip(1)
                .step_by(2)
            {
                if after.trim_start().starts_with(':') {
                    self.add(format!("the name \"{before}\""));
                }
            }
        }
        syn::visit::visit_macro(self, of);
    }
}

/// The shape a source has.
fn shape(name: &str, source: &str, look: Look) -> BTreeSet<String> {
    let file = syn::parse_file(source).unwrap_or_else(|e| panic!("{name}: {e}"));
    let left_out = READ_ONLY.iter().filter(|(file, ..)| *file == name);
    let mut shape = Shape {
        look,
        without: left_out.map(|(_, kind, _)| *kind).collect(),
        lines: BTreeSet::new(),
    };
    shape.visit_file(&file);
    shape.lines
}

/// The shape of a contract in the sources.
fn shape_of(contract: &Contract, sources: &[(String, String)]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (place, look) in contract.places {
        let files = sources.iter().filter(|(name, _)| is_in(name, place));
        let mut any = false;
        for (name, source) in files {
            any = true;
            out.extend(shape(name, source, *look));
        }
        assert!(any, "{}: no file {place}", contract.name);
    }
    out
}

fn is_in(name: &str, place: &str) -> bool {
    name == place || place.ends_with('/') && name.starts_with(place)
}

/// A version: `major.minor`.
type Version = (u32, u32);

fn version(text: &str) -> Option<Version> {
    let (major, minor) = text.trim().split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The version of each contract in the table of the page, and every version
/// its list of changes tells.
fn page(text: &str) -> (BTreeMap<String, Version>, BTreeSet<(String, Version)>) {
    let (mut now, mut told) = (BTreeMap::new(), BTreeSet::new());
    for row in text.lines().filter(|l| l.starts_with("| `")) {
        let mut cells = row.split('|').skip(1).map(str::trim);
        let name = cells
            .next()
            .unwrap_or_default()
            .trim_matches('`')
            .to_owned();
        let Some(version) = cells.next().and_then(version) else {
            continue;
        };
        // The table of the contracts comes first, that of the changes after.
        if text.find(row) < text.find("## Ce qui a changé") {
            let before = now.insert(name.clone(), version);
            assert_eq!(before, None, "{PAGE} has two rows for {name}");
        } else {
            told.insert((name, version));
        }
    }
    (now, told)
}

/// The least version a change asks for, or None when nothing changed.
fn asked(kept: &BTreeSet<String>, now: &BTreeSet<String>, was: Version) -> Option<Version> {
    if kept == now {
        None
    } else if kept.is_subset(now) {
        Some((was.0, was.1 + 1))
    } else {
        Some((was.0 + 1, 0))
    }
}

/// What a changed contract says to whom changed it.
fn changed(name: &str, kept: &BTreeSet<String>, now: &BTreeSet<String>, wants: Version) -> String {
    let mut out = format!(
        "the contract « {name} » changed: it needs the version {}.{} in {PAGE}, then its shape kept \
         (see the top of crates/vyron-core/tests/contracts.rs)",
        wants.0, wants.1
    );
    out.extend(kept.difference(now).map(|l| format!("\n  - {l}")));
    out.extend(now.difference(kept).map(|l| format!("\n  + {l}")));
    out
}

/// The number the code gives, or None when only the page has one.
fn number(contract: &Contract) -> Option<(u32, Option<u32>)> {
    let read = |file: &str| std::fs::read_to_string(root().join("crates").join(file)).unwrap();
    match contract.number {
        Number::Page => None,
        Number::Constant(file, name) => {
            let text = read(file);
            let after = text.split_once(&format!("const {name}:")).unwrap().1;
            let value = after.split_once('=').unwrap().1.split_once(';').unwrap().0;
            Some((value.trim().parse().unwrap(), None))
        }
        Number::Extensions => {
            let text = read("vyron-extensions/src/api.rs");
            let api = text.split_once("const API: Api = Api {").unwrap().1;
            let part = |name: &str| -> u32 {
                let after = api.split_once(&format!("{name}:")).unwrap().1;
                let digits = after.trim_start().split(|c: char| !c.is_ascii_digit());
                digits.into_iter().next().unwrap().parse().unwrap()
            };
            Some((part("major"), Some(part("minor"))))
        }
    }
}

fn kept_at(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts");
    folder.join(format!("{name}.txt"))
}

/// The version and the shape kept for a contract.
fn kept(name: &str) -> Option<(Version, BTreeSet<String>)> {
    let text = std::fs::read_to_string(kept_at(name)).ok()?;
    let mut lines = text.lines();
    let version = lines.next()?.strip_prefix("version ").and_then(version);
    Some((version.unwrap(), lines.map(str::to_owned).collect()))
}

#[test]
fn a_contract_does_not_change_without_its_version() {
    let sources = reading::sources();
    let text = std::fs::read_to_string(root().join(PAGE)).unwrap();
    let (said, told) = page(&text);
    let keep = std::env::var("VYRON_CONTRACTS").is_ok_and(|v| v == "keep");
    let mut wrong = Vec::new();
    for contract in CONTRACTS {
        let name = contract.name;
        let Some(&version) = said.get(name) else {
            wrong.push(format!("the contract « {name} » has no row in {PAGE}"));
            continue;
        };
        let (major, minor) = version;
        if !told.contains(&(name.to_owned(), version)) {
            wrong.push(format!(
                "{PAGE} does not tell what {name} {major}.{minor} changed"
            ));
        }
        if let Some((a, b)) = number(contract)
            && (a, b.unwrap_or(minor)) != version
        {
            wrong.push(format!(
                "{name} is {major}.{minor} in {PAGE}, and not in the code"
            ));
        }
        let now = shape_of(contract, &sources);
        assert!(
            !now.is_empty() || name == "refused-folders",
            "{name} is empty"
        );
        let before = kept(name);
        let wants = match &before {
            None => Some((1, 0)),
            Some((was, shape)) => asked(shape, &now, *was),
        };
        let least = wants.or(before.as_ref().map(|(was, _)| *was)).unwrap();
        let ready =
            wants.is_none() || version >= least && Some(version) != before.as_ref().map(|b| b.0);
        if keep && ready {
            let mut text = format!("version {major}.{minor}\n");
            for line in &now {
                text.push_str(line);
                text.push('\n');
            }
            std::fs::write(kept_at(name), text).unwrap();
        } else if let Some(wants) = wants {
            let none = BTreeSet::new();
            let shape = before.as_ref().map_or(&none, |(_, shape)| shape);
            wrong.push(changed(name, shape, &now, wants));
        } else if before.is_some_and(|(was, _)| was != version) {
            wrong.push(format!(
                "{name} is {major}.{minor} in {PAGE}, and its shape is kept with another version"
            ));
        }
    }
    for name in said
        .keys()
        .filter(|n| CONTRACTS.iter().all(|c| c.name != *n))
    {
        wrong.push(format!("{PAGE} has a row for {name}, which is no contract"));
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Whether a source keeps something, or gives it to others.
fn keeps(source: &str) -> bool {
    let bare = reading::bare(source);
    let written = |text: &str| text.contains("Serialize") || text.contains("Deserialize");
    let mut derived = bare.split("derive(").skip(1);
    let mut implied = bare.split("impl").skip(1);
    let by_itself = |part: &str| {
        let asked = part.split_once(" for ").map_or("", |(asked, _)| asked);
        asked.len() < 60 && !asked.contains(['{', ';']) && written(asked)
    };
    derived.any(|part| written(part.split(')').next().unwrap_or_default()))
        || implied.any(by_itself)
        || ["write(", "write_both(", "append_line(", "is_newer("]
            .iter()
            .any(|sign| bare.contains(&format!("safe_file::{sign}")))
}

/// The files that keep something, and are neither of a contract nor in `others`.
fn strangers(sources: &[(String, String)], others: &[(&str, &str)]) -> Vec<String> {
    let known = |name: &str| {
        let mut places = CONTRACTS.iter().flat_map(|c| c.places);
        places.any(|(place, _)| is_in(name, place)) || others.iter().any(|(o, _)| *o == name)
    };
    let of = sources
        .iter()
        .filter(|(name, source)| !known(name) && keeps(source));
    of.map(|(name, _)| name.clone()).collect()
}

#[test]
fn what_is_written_down_has_a_contract() {
    let sources = reading::sources();
    let new = strangers(&sources, OTHERS);
    assert!(
        new.is_empty(),
        "these files keep something, or give it to others: they need a contract, or a reason in OTHERS\n{}",
        new.join("\n")
    );
    for (name, _) in OTHERS {
        let without: Vec<_> = OTHERS.iter().filter(|(o, _)| o != name).copied().collect();
        let asks = strangers(&sources, &without);
        assert_eq!(asks, [*name], "OTHERS no longer needs {name}");
    }
}

#[test]
fn each_way_to_change_a_contract_is_seen() {
    let of = |source: &str, look| shape("x.rs", source, look);
    let before = "#[derive(Serialize)] struct A { b: u8 }";
    let kept = of(before, Look::Kept);
    let asks = |source: &str| asked(&kept, &of(source, Look::Kept), (1, 4));
    // The same, told another way.
    assert_eq!(
        asks("/// A.\n#[derive(Clone, Serialize)]\npub struct A {\n    b: u8, // B\n}"),
        None
    );
    assert_eq!(asks(&format!("{before} struct Mine;")), None);
    assert_eq!(
        asks(&format!(
            "{before} #[cfg(test)] mod t {{ #[derive(Serialize)] struct T; }}"
        )),
        None
    );
    // One more thing.
    assert_eq!(
        asks("#[derive(Serialize)] struct A { b: u8, #[serde(default)] c: u8 }"),
        Some((1, 5))
    );
    assert_eq!(
        asks(&format!(
            "{before} fn f() {{ #[derive(Deserialize)] enum E {{ F }} }}"
        )),
        Some((1, 5))
    );
    // Another thing, or one less.
    for other in [
        "#[derive(Serialize)] struct A { b: u16 }",
        "#[derive(Serialize)] struct A { #[serde(rename = \"c\")] b: u8 }",
        "#[derive(Serialize)] #[serde(deny_unknown_fields)] struct A { b: u8 }",
        "#[derive(Serialize)] struct A;",
        "",
    ] {
        assert_eq!(asks(other), Some((2, 0)), "{other}");
    }
}

#[test]
fn what_a_crate_gives_is_read_whole() {
    let source = "pub use a::B;\npub const N: u8 = 1;\n#[derive(Debug)] pub struct S { pub a: u8, b: u8 }\n\
        impl S { pub fn f(&self) -> u8 { self.b } fn g() {} }\nimpl Display for S {}\n\
        pub trait T { fn t(&self); }\npub enum E { A(u8), B { c: u8 } }\npub type U = S;\n\
        mod host { unsafe extern \"C\" { #[link_name = \"log\"] fn l(at: u8); } }\n\
        #[macro_export] macro_rules! m { () => {}; }\nfn hidden() {}\n";
    let lines: Vec<String> = shape("x.rs", source, Look::Public).into_iter().collect();
    let wanted = [
        "E::A (u8)",
        "E::B { c : u8 }",
        "S has private fields",
        "S.a: u8",
        "S: Debug",
        "S: Display",
        "S: fn f (& self) -> u8",
        "const N : u8 = 1",
        "enum E",
        "import # [link_name = \"log\"] fn l (at : u8)",
        "macro m () => { } ;",
        "pub use a :: B ;",
        "struct S",
        "trait T: fn t (& self) ;",
        "type U = S",
    ];
    let squeeze = |s: &str| s.replace([' ', ';'], "");
    let lines: Vec<String> = lines.iter().map(|l| squeeze(l)).collect();
    assert_eq!(lines, wanted.map(squeeze));
}

#[test]
fn the_words_of_a_base_are_read() {
    let source = "const A: &str = \"CREATE TABLE a\"; const B: usize = 3; fn f() { g(\"h\"); }\n\
        #[cfg(test)] const C: &str = \"c\";";
    let words: Vec<String> = shape("x.rs", source, Look::Words).into_iter().collect();
    assert_eq!(words.len(), 1, "{words:?}");
    assert!(words[0].contains("CREATE TABLE a"));
}

#[test]
fn the_names_of_a_file_written_by_hand_are_read() {
    let source = "fn f(v: V) { v.get(\"a\"); v[\"b\"]; json!({ \"c\": 1, \"d\": \"e\" }); g(\"h\"); }\n\
        #[test] #[cfg(test)] fn t() { json!({ \"z\": 1 }); }";
    let names: Vec<String> = shape("x.rs", source, Look::ByHand).into_iter().collect();
    assert_eq!(
        names,
        ["a", "b", "c", "d"].map(|n| format!("the name \"{n}\""))
    );
}
