# VYRON — Code without limits.

**English** · [Français](README.fr.md) · [Español](README.es.md)

**VYRON**, the next-generation professional IDE written exclusively in Rust (`crates/`), and its presentation website (`site/`).
The site is written **only in [Rythme](https://github.com/maxlestage/Rythme)**, with the web framework **[Facile](https://github.com/maxlestage/Facile)**.

**Live:** https://maxlestage.github.io/VYRON/

## What is inside

- **16 pages per language**: the home page, 13 pages (features, languages, tools, AI, extensions, exclusives, architecture, performance, security, download, roadmap, FAQ, about), the legal notice and privacy. Each page has its own color, an animated hero, and links to the previous and next pages.
- **3 languages**: French (`/`), English (`/en/`), Spanish (`/es/`), with `hreflang`, a sitemap and a localized 404 page.
- **Mobile first**, with no horizontal scrolling at any width (checked from 320 px to desktop).
- **Lots of animations**, in CSS only: page-to-page transitions (View Transitions), where the icon of a card flies into the hero of its page; aurora, starfield, 3D letters, typing, counters, scroll-driven reveals, gauges, orbits, marquee. They all stop under `prefers-reduced-motion`.
- **4 live islands written in Rythme**, compiled to WebAssembly by Facile:
  - an editor that types Rust, RYTHME and Python code, with AI suggestions and a build;
  - a command palette;
  - an AI assistant that proposes a diff;
  - a theme switcher.
- **PWA**: a manifest, a service worker, an offline mode and installable icons.
- **A complete footer**: product, features, developers, ecosystem, platforms, legal pages and language switch.

```
site/
  app.ry            routes, PWA, robots.txt, sitemap.xml, /health
  textes.ry         every text, in fr / en / es
  accueil.ry        the home page
  produit.ry        the 13 pages of VYRON
  contenu.ry        their names, colors, titles, FAQ, download, about
  sections.ry       the sections the pages are made of
  mise_en_page.ry   header, mobile menu, footer, <head>
  pages.ry          legal notice, privacy, 404
  coloration.ry     code highlighting, on the server
  icones.ry         SVG icons and logo
  client/*.ry       the islands (editor, palette, assistant, themes)
  public/           CSS and images
  tests/            the tests (facile test site)
```

## The software (phase 1 — Foundations)

VYRON itself is in `crates/`, in Rust (edition 2024, Rust 1.100), with an interface drawn by **egui**.

```
crates/
  vyron-core        commands, shortcuts, languages, the log, texts in fr / en / es
  vyron-editor      VYRON's own text engine: a balanced rope, selections, history
  vyron-settings    settings in TOML (user, then project), themes, recent folders
  vyron-filesystem  project tree, UTF-8 / UTF-16, LF / CRLF, atomic saves, a files thread
  vyron-nvim        a real Neovim inside VYRON (msgpack-RPC, ext_linegrid), Neovide-compatible
  vyron-ui          the window: menus, explorer, tabs, editor, panels, palette, preferences
  vyron-app         the `vyron` program
themes/             VYRON Dark, VYRON Light, VYRON Aurora
```

What works today: open a folder or files (also by drag and drop), browse the project, edit with undo and redo, save without ever leaving half a file, keep the encoding and line endings of each file, the command palette (`Ctrl+Shift+P`), the preferences, three themes, three languages, panels that can be moved and hidden, a confirmation before losing changes. The places of the later phases (terminal, Git, debugger, AI…) are already in the window, each saying which phase brings it.

### The editor

Code is colored for 23 languages (Rust, Python, JavaScript / TypeScript, C / C++ / C#, Java, Kotlin, Swift, Dart, Go, PHP, Ruby, HTML, CSS, SQL, TOML, JSON, YAML, Markdown, shell…), in JetBrains Mono with comments in italics. On the right, a **minimap** shows the whole file with the names of its sections (`// #region`, `// MARK:`, `#pragma mark`): a click or a drag goes there. Indentation guides, a caret that glides, panels that slide, and *Open Editors* above the project, as in VS Code. Each of these can be turned off in the preferences (*Commonly Used* gathers the settings changed the most).

### Neovim and Neovide: the same plugins

Turn on *Neovim Mode* (`Ctrl+Alt+N`, or the Neovim button of the activity bar) and the editor becomes a real **Neovim** (`nvim --embed`), drawn by VYRON. Since it is Neovim itself, everything works as in Neovide: your `init.lua` or `init.vim`, lazy.nvim, Treesitter, LSP, Telescope, your color scheme, `NVIM_APPNAME`.

- VYRON finds Neovim like Neovide does: `[neovim] path`, then `$NEOVIM_BIN`, then `neovim-bin` in Neovide's `config.toml`, then the `PATH`.
- `g:neovide` is set before your configuration is read (turn it off with `neovide_compatible = false`), so the `if vim.g.neovide then … end` blocks apply. `g:vyron` is set too.
- `guifont` (families and `:h` size), `linespace`, `neovide_scale_factor`, `neovide_padding_*`, `neovide_cursor_animation_length` and `neovide_hide_mouse_when_typing` are followed; the font of Neovide's `config.toml` is used when `guifont` is empty.
- The explorer follows the file of Neovim; opening a file in VYRON opens it in Neovim; closing VYRON lets Neovim ask what to do with unsaved buffers (`:confirm qa`).

### Settings like Visual Studio Code

*Preferences* (`Ctrl+,`) has parts (appearance, editor, files, explorer, Neovim, Visual Studio Code, layout, shortcuts) and a search, and every setting shows its key. Everything is also in `settings.toml`, which only keeps what differs from the defaults.

- Your VS Code `settings.json` (Code, Code - OSS, VSCodium) is read under VYRON's own settings, and so is a project's `.vscode/settings.json`: `editor.tabSize`, `editor.insertSpaces`, `editor.fontSize`, `editor.lineNumbers`, `files.exclude`, `files.insertFinalNewline`, `files.trimTrailingWhitespace`, `window.zoomLevel`, `workbench.colorTheme` and `explorer.fileNesting.*`.
- **File nesting**, with the rules of VS Code (`${capture}`, `${basename}`, `${extname}`, `${dirname}`): `Cargo.lock` under `Cargo.toml`, `main.js` under `main.ts`, the READMEs and licences under `README.md`. The rules can be edited in the preferences (`explorer.file_nesting.patterns`).

Every push checks the formatting, runs Clippy and the tests (including tests that drive the window: clicks, keys, typing), then builds VYRON for **Linux, Windows and macOS (Apple silicon and Intel)**. The programs are attached to the run, in *Actions → CI → Artifacts*.

## Working from a phone only

Edit a file on github.com (or in the GitHub app), then commit on any branch.
Everything else is automatic:

1. **CI** installs Rythme and Facile. It runs `facile check site` and `facile test site`, then tries the static export.
2. If everything passes, the branch is **merged into `master` by itself**. A branch whose name starts with `wip/` is only tested.
3. **GitHub Pages** is published from `master`.

### One-time setup

- *Settings → Pages → Source*: **GitHub Actions**.

## On a computer (optional)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # static export in dist/
```

© 2026 Maxime Nathan Lestage. All rights reserved: see [LICENSE](LICENSE).
