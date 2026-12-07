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

## The software (7 phases of 10 done)

VYRON itself is in `crates/`, in Rust (edition 2024, Rust 1.100), with an interface drawn by **egui**.

```
crates/
  vyron-core        commands, shortcuts, languages, the log, texts in fr / en / es
  vyron-editor      VYRON's own text engine: a balanced rope, selections, history
  vyron-settings    settings in TOML (user, then project), themes, recent folders
  vyron-filesystem  project tree, UTF-8 / UTF-16, LF / CRLF, atomic saves, a files thread
  vyron-git         Git: repository state, changed lines, commit, branches, sync
  vyron-lsp         language servers (LSP): errors, completion, definitions, renaming
  vyron-terminal    the terminal: the shell in a pseudo-terminal, a complete VT emulator
  vyron-dap         the debugger (DAP): lldb-dap, GDB, debugpy, Delve
  vyron-ai          the assistant: providers, local models, tokens and prices
  vyron-agent       the autonomous agent: tools confined to the project, every change undoable
  vyron-extensions  the extensions: Wasmtime sandbox, permissions, installing, catalog
  vyron-extension-sdk  the official Rust SDK for writing an extension
  vyron-nvim        Neovim (optional): nvim --embed, window by window (ext_multigrid), as Neovide does
  vyron-ui          the window: menus, explorer, tabs, editor, panels, palette, preferences
  vyron-app         the `vyron` program
themes/             35 themes: 31 of VYRON, Ayu (Dark, Mirage, Light) and Dracula
```

What works today: open a folder or files (also by drag and drop), browse the project and work on its files from the explorer (a right click: new file or folder, `a/b/c.rs` making the folders on the way, rename, move to the trash, copy the path, show in the file manager, a terminal in that folder), reorder tabs by dragging them, close tabs by the handful (right-click a tab: the others, those to the right, the saved ones, all; VYRON asks about each changed file in turn; `Ctrl+Shift+T` reopens the last one closed, the caret where it was), edit with undo and redo, save without ever leaving half a file (or let VYRON save by itself, a moment after the last change or when you leave the tab: *File › Auto Save*), follow the files changed by another program (Git, a formatter…): read again when there is nothing unsaved, a warning and *Reload from Disk* otherwise, keep the encoding and line endings of each file, the command palette (`Ctrl+Shift+P`), Go to File, find and replace, find in the whole project, the preferences, 35 themes, three languages, panels that can be moved and hidden, a confirmation before losing changes, and the next launch picks up where you left off: the last folder, its tabs, each caret where it was (each recent folder keeps its own tabs; *Pick up where you left off* in the preferences turns it off). The places of the later phases are already in the window, each saying which phase brings it.

### An interface made for long days

VYRON is its own editor: it needs no other program and imports nothing from one. Its interface is made for those who spend their days in front of a screen.

- **Islands**: the explorer, the editor and the panels float on a darker base, with rounded corners and soft borders; the title and status bars melt into it, so only the code stands out.
- **35 themes**, each with its 37 colors of code, chosen right from the welcome screen (filter All, Dark, Light):
  - VYRON's own: Dark, Light (on warm paper), **Ember** (warm, with little blue light, for the evening), Aurora, **Abyss** (the deep sea, blue and calm), **Nebula** (violet and rose), **Sylve** (a forest at night), **Dune** (sand and terracotta, light), **Sakura** (pale pink, light), **Nuit** (ink blue and a silver moon), **Aube** (a peach sky, light), **Néon** (signs in pink, cyan and lime on black), **Papier** (black ink on paper, very few colors, light), **Forêt** (pines and autumn leaves), **Océan** (teal and coral), **Carbone** and **Graphite** (neutral grays, with a teal or amber accent), **Ardoise** (blue slate and lavender), **Crépuscule** (plum and a setting sun), **Givre** (pale blue, light), **Contraste** (the strongest contrast, for eyes that need it), **Volcan** (basalt and lava), **Cacao** (chocolate and caramel), **Bordeaux** (wine and old gold), **Phosphore** (the green of an old terminal), **Encre** (almost no colors, for reading at night), **Prisme** (colors that color-blind eyes tell apart too, after the palette of Okabe and Ito), **Lavande**, **Menthe**, **Corail** and **Brume** (light);
  - **Ayu** Dark, Mirage and Light, by Ike Ku, and **Dracula**, by Zeno Rocha, with their original colors under the MIT license (the notice is in each file of `themes/`).
  A test checks that the text and every color of code can be read on the background of each theme.
- **Focus Mode** (`Ctrl+Alt+Z`): only the code is left, in a centered column.
- **Split editor** (`Ctrl+\`, *View › Split Editor*): two sides, each with its own scroll, carets and folds, even on the same file; what is typed on one side shows on the other at once, and its carets follow the text. A click chooses a side, as do `Ctrl+1` and `Ctrl+2`; the tabs, the explorer and the commands act on the chosen side. `Ctrl+\` again joins them.
- **Assistant** (`Ctrl+L`, the ✦ tab of the right sidebar): a conversation with the model of your choice. It works at once, free and without a key (Pollinations); Ollama and LM Studio keep everything on your machine; some twenty other providers are ready (OpenRouter, Groq, Gemini, Mistral, Cerebras, GitHub Models, Hugging Face, Anthropic, OpenAI, DeepSeek…), plus any OpenAI-compatible server. Models are read live from the provider, the free ones marked; the key is pasted in the settings (*Save and test* checks that it works) and kept in `keys.toml`, a file only you can read, never in the settings; otherwise it is read from the provider's environment variable (`GROQ_API_KEY`…), and a project cannot send the assistant elsewhere. The **thinking level** (Low, Medium, High, Extra, Max) is told to each provider its own way, and asked again without it if refused; the **reasoning** of the models that think unfolds above the answer. The selection, or the active file and the line of the caret, goes with the question (a click on its chip takes it off); the answer is written as it comes, in Markdown, and each block of code goes in at the caret or to the clipboard in one click. Nothing is sent until you ask; *Stop* ends an answer, *Retry* asks again. Under each answer, the tokens sent and received, as the provider counted them (estimated when it does not), and what it cost; the menu of models shows the price of each, per million tokens. With Ollama, models are downloaded from the same menu (a few good ones offered, a progress bar, *Stop*) and removed from the machine with the bin.
- **Mentions and project rules**: in the question, `@` proposes the files of the project (`@src/main.rs`, or just `@main.rs` when the name is unique), `@selection`, `@problems` (the errors and warnings found), `@diff` (the changes not committed, with the new files) and `@terminal` (its last lines); arrows to choose, `Tab` or `Enter` to take. What was named shows as chips on the question. The **rules of the project** — `AGENTS.md`, `VYRON.md`, `.vyron/rules.md` and `.vyron/rules/*.md`, `.cursorrules`, `.cursor/rules/*.mdc`, `.windsurfrules`, `.rules`, `.github/copilot-instructions.md`, `GEMINI.md` — go with every question, every task of the agent and every *Edit with the Assistant*; the files used are named under the question.
- **Edit with the Assistant** (`Ctrl+Shift+I`): select lines (or nothing, to write code at the caret) and say what to change. The change is shown line by line, removed and added, as it is written; *Accept* (`Ctrl+Enter`) puts it in the file as one step, which one undo takes back, *Reject* (`Esc`) leaves everything as it was.
- **Fix with AI** (the ✦ button before each problem of the *Problems* panel, or the command, the caret on the line): the lines of the problem the language server reports and its message go to the assistant; the fix shows line by line, to accept or reject.
- **Agent** (the *Agent* toggle by the question, or *Give the Agent a Task* in the palette): it works alone in the project, one step at a time, with any provider, the free ones included: it lists, reads and searches the files, edits and writes them, and runs a command (build, tests…) only once you allow it, once or for the whole task. Each step shows in the panel, its result one click away; the editor follows the files it changes. No path leads out of the project, `.git` is not touched, a command stops after two minutes. At the end, the files changed, each with its lines added and removed: keep them, or undo one, or all. *Stop* ends it at once, its changes kept to review.
- **AI actions on the code** (right click in the editor, or *Tools › AI*): **explain** the selection or the file, write its **documentation comments**, write its **tests**, make it **faster** or **simpler**. Each change is shown line by line before it goes in, as with *Edit with the Assistant*.
- **Commit message by AI** (the ✦ button beside *Commit* in the Git panel): the staged changes, or all of them, are read and the message is written in the language and style of your recent commits, ready to read over.
- **AI Shell** (*Tools › AI › AI Shell*): say what you want to do (“find the files over 100 MB changed this month”) and the command for your system and shell is written. Before it runs, VYRON says what it could break: files deleted recursively, administrator rights, uncommitted work thrown away, a forced push, a downloaded script run, a disk written, rights opened to all, data deleted from a database, processes killed. A risky command only runs once you tick that you understand; it can also go into the terminal without running. *Explain the terminal* sends its last lines to the AI, which says what happened and how to fix the error.
- **AI Review** (*Tools › AI › AI Review*): your uncommitted changes, or the whole branch compared with `main`, read as a colleague would: bugs, weaknesses, forgotten cases, missing tests, each remark marked serious, to fix or suggestion, and a click away from its line.
- **AI Translate** (right click, or *Tools › AI › AI Translate*): the file or the selection rewritten in another of 28 languages, idiomatically (types, standard library, error handling), opened in a new tab beside the original.
- **Suggestions as you type** (*Toggle AI Suggestions*, or the assistant's preferences): a moment after the last key, the model proposes what follows, in grey after the caret; `Tab` takes it, `Escape` leaves it, and typing what it proposes keeps the rest. Off until you turn them on, since the text around the caret goes to the provider; *Suggest What Follows (AI)* (`Alt+\`, `Ctrl+\` on a Mac) asks for one at any time.
- **Debugger** (*Debug* menu, `F5`): a click in the margin (or `F9`) puts a breakpoint, which follows its line as the text changes. `F5` saves, builds what must be built (Cargo for Rust, the C compiler for a C or C++ file) and starts the program under lldb-dap or GDB (debugpy for Python); it stops at the breakpoints, the line lights up in the editor, and the *Debug* panel shows the variables (to unfold), the call stack (a click shows a frame) and the console: what the program writes, and expressions to evaluate. While it is stopped, the value of each variable is written at the end of the lines of the function that use it (a structure by its fields: `a = {x = 1, y = 2}`). `F10`, `F11` and `Shift+F11` step over, into and out, `F6` pauses, `Shift+F5` stops, `Ctrl+Shift+F5` restarts.
- **Markdown preview** (`Ctrl+Shift+V`, or the button at the top right of a `.md` file): the document laid out beside its text, updated as you type: titles, lists, tasks, quotes and GitHub notes (`> [!TIP]`), tables, struck text, blocks of code in the colors of their language. It follows the caret; a double click on a passage brings the caret there; links open the browser, another file, or a title of the document.
- **Breaks**: VYRON counts the time spent working and proposes a break (every 50 minutes by default, for 5 minutes, both in *Preferences → Comfort*); during the break, a breathing circle and a countdown. Every 20 minutes, a reminder to look 20 seconds into the distance to rest the eyes. A moment without touching anything counts as a break.
- **A welcome screen** with large tiles (new file, open a folder, open a file, commands), the recent folders, the themes and a few tips.
- **The logo**: a V in a hexagon, from cyan to pink, on a night tile lit in violet and teal; it is also the icon of the window.

### Find your way

- **Go to File** (`Ctrl+P`): a few letters of the name are enough, and the name of the file counts more than its folder. The list of the project is read on a thread of its own, never blocking the window.
- **Go to Line** (`Ctrl+G`): `120`, or `120:8` for the column.
- **Emmet**: in HTML, JSX/TSX, Vue, Svelte, Astro and PHP, an abbreviation then `Tab` writes the HTML — `ul>li.item$*3`, `nav>a[href=#]{Home}+a{About}`, `(header>h1)+main+footer`, `table>tr*2>td*3`, `!` for a whole page; the tag left out is guessed (`li` in a list, `td` in a row), the caret lands in the first empty place, one undo takes it back. In CSS, SCSS and Less, `m10-20` gives `margin: 10px 20px;`, `w100p` `width: 100%;`, `c#f` `color: #fff;`, `df`, `jcsb`, `posa!`… A plain word is left alone, and the setting `editor.emmet` turns it off.
- **Snippets**: a prefix then `Tab` writes its snippet — `fn`, `test`, `match`, `for`, `iferr`, `def`, `main`, `rfc`… for some fifteen languages — and `Tab` goes from one place to fill to the next (`Shift+Tab` back, `Escape` leaves); a place used twice is typed once, at each of its places. Your own snippets, in the format of VS Code: `snippets/` beside the settings (`rust.json`, `*.code-snippets`), or in the project, `.vyron/snippets/` and `.vscode/*.code-snippets`, so the team shares them. The variables of VS Code work (`$TM_FILENAME_BASE`, `$CLIPBOARD`, `$CURRENT_YEAR`, `$UUID`…), and the snippets the language servers propose get their places too. The setting `editor.snippets` turns it off.
- **Tags that close themselves**: in HTML, XML, JSX/TSX, Vue, Svelte, Astro and PHP, `>` after `<div class="a"` writes `</div>` after the caret, and `</` finishes the closest tag left open (the void elements of HTML, the comments, the scripts and the generic types of TypeScript are recognized). Changing the name of a tag changes the name of its pair as you type, undone with it in one step. The setting `editor.close_tags` turns it off.
- **Find and replace** (`Ctrl+F`, `Ctrl+Alt+F`): a bar over the code, every match lit, a counter ("3 of 17"), match case, whole words and regular expressions as options (`fn (\w+)` replaced with `pub fn $1`; a badly written expression says why), `Enter` and `Shift+Enter` to go from one to the next, `F3` and `Shift+F3` from the code. *Replace all* is undone in one step.
- **Find in Project** (`Ctrl+Shift+F`): every file is read on a thread of its own (up to 5,000 matching lines, without binary files, files over 4 MB or excluded folders), with the same options, regular expressions included (line by line). The results are grouped by file, and a click opens the file at the right line.
- **Replace in Project** (`Ctrl+Shift+H`, or the arrow beside the field): each match shows struck through, followed by what it becomes (`$1` included). *Replace all* asks first; a button on each file replaces in that one only. Open files change in the editor, as one step to undo; the others are written at once, in their own encoding and line endings. Files open with changes are searched as they are in the editor.
- **Lines**: comment or uncomment (`Ctrl+/`, in the language of the file), duplicate (`Ctrl+Shift+D`), move up or down (`Alt+↑`, `Alt+↓`), copy up or down (`Alt+Shift+↑`, `Alt+Shift+↓`), delete (`Ctrl+Shift+K`). `Ctrl+Enter` opens a line below, wherever the caret is, `Ctrl+Shift+Enter` above; `Alt+Shift+A` puts the selection or the line in a block comment (`/* */`, `<!-- -->`…); `Ctrl+Shift+\` jumps to the matching bracket.
- **Transform** (Edit menu or palette): sort lines A → Z or Z → A, remove duplicate lines, join lines, uppercase or lowercase, trim trailing whitespace. With nothing selected, sorting works on the whole file and case changes on the word at the caret; every caret counts, and one undo cancels it all.
- **Folding**: an arrow in the margin folds a block (the body of a function, of a class, of a loop…) under its first line; with braces, the closing one folds with it (`fn main() { ⋯ }`). `Ctrl+Shift+[` folds the block of the caret, `Ctrl+Shift+]` opens it (`Cmd+Alt+[` and `Cmd+Alt+]` on macOS); *Fold All* and *Unfold All* are in *Edit › Folding*. The arrows step over a folded block, and going to a line it hides opens it.
- **Sticky scroll**: while scrolling, the first lines of the blocks you are in (`impl`, function, loop…) stay at the top of the editor, a head written on several lines by its first one (`pub fn show(`); a click goes there. A jump far away (Go to Line, a search) brings the line to the middle of the view. Can be turned off in the settings (`editor.sticky_scroll`).
- **Several carets**: `Ctrl+D` selects the word, then adds a caret at each of its next occurrences; `Ctrl+Shift+L` takes them all. `Alt+click` adds or removes a caret, `Ctrl+Alt+↑` and `Ctrl+Alt+↓` add one above or below, `Alt+Shift+drag` selects a column, `Escape` goes back to one. Whatever you type, delete, paste (one line per caret when the counts match), comment or indent happens at every caret, and is undone in one step. The *Selection* menu gathers all of it.
- **Bookmarks** (`Ctrl+F2`, `Cmd+F2` on a Mac): a ribbon in the margin marks a line to come back to; `Shift+F2` goes to the next one, in this file and then in the other open files, `Ctrl+Shift+F2` to the previous one. They follow the text as you type above them and come back with the session.
- **Expand Selection** (`Alt+Shift+→`, `Ctrl+Shift+Cmd+→` on a Mac): each press takes a step out — the word, the inside of the string, the string with its quotes, the inside of the brackets, the brackets, the line, the block, the whole file; `Alt+Shift+←` takes the steps back. With several carets, each one grows.

### Git in the editor

- **In the margin**: a green bar for added lines, a blue one for changed lines, a red triangle where lines were removed. Hover it for a hint; a click opens a card with the old lines, a button to put them back, and the full differences. `Alt+F5` and `Alt+Shift+F5` jump from one change to the next.
- **The author of the line**: at the end of the line of the caret, who changed it last, when, and the message of the commit (“Ada, 3 days ago · Fix the parser”); a line changed since is “You, not committed yet”. Hover it for the commit, the address and the date. Git is asked once per commit, and the lines are followed through what you type. *Preferences → Editor → Author of the line* turns it off.
- **The Git view** (`Ctrl+Shift+G`): the branch with what is ahead (↑) and behind (↓), the staged files and the others. `+` stages, `−` unstages, the arrow discards (after a question). A click shows the differences, a double click opens the file. Write the message, `Ctrl+Enter` commits (everything, when nothing is staged); *Amend the last commit* is one tick away. The `?` button explains each step.
- **Branches**: a click on the branch in the status bar lists them, here and on the remotes; type a name that is no branch yet, and it is made. **Sync**: fetch, pull and push from the head of the Git view or the palette, on a thread of their own; a branch that follows nothing yet is pushed to the remote, and follows it from then on. Git keeps your credentials, as in a terminal.
- **Merge conflicts**: after a merge, a rebase or a cherry-pick, the two sides of each conflict are coloured — green what your branch has, blue what comes in, yellow the base when Git writes it (`merge.conflictStyle = diff3` or `zdiff3`). A bar under the text says which conflict of how many, goes from one to the next, and keeps the current side, the incoming one, both, or the base; *Merge with AI* asks the assistant to bring the two together, the change shown before it goes in. `Ctrl+Z` undoes each choice.
- **In the explorer**: each file has its letter (M changed, A added, U new, D deleted) and its color; a folder shows a dot when something inside changed.
- Nothing to install: VYRON uses the `git` already on the computer, and offers to create a repository when the folder has none.

### The terminal

- **Your own shell** (bash, zsh, fish, PowerShell…), opened in the folder of the project, in the bottom panel: `` Ctrl+` `` shows it or goes back to the code, `` Ctrl+Shift+` `` opens another one in a tab (on keyboards without a backtick, the key under Escape does it). Colors, bold, italic, full-screen programs (vim, htop, less), the mouse of the programs that ask for it: a complete terminal, the engine of Alacritty.
- `Ctrl+C` copies the selection, or stops the program when nothing is selected; `Ctrl+V` pastes. Double click selects a word, triple click the line. The wheel or `Shift+Page Up` go back in the history (10,000 lines); a button brings back down.
- **`Ctrl+click`** on `src/main.rs:12:5` in the output of a compiler opens the file at that line; on an address, the browser.
- *Run Selection in Terminal* sends the lines chosen in the editor. When the shell ends, `Enter` starts a new one. The `?` button sums all of it up.

### Tasks

- **What the project knows how to do**, found in its files: `Cargo.toml` (build, check, test, run, clippy, fmt), the scripts of `package.json` (run with npm, pnpm, yarn or bun, after the lock file), the targets of a `Makefile`, the recipes of a `justfile`, `go.mod`.
- `Ctrl+Shift+B` builds; *Run Test Task* runs the tests; *Run Task…* lists everything, to pick by typing a few letters; *Rerun Last Task* runs the last one again.
- Each task runs in a terminal tab of its own, named after it, in the folder of the project; running it again replaces that tab rather than piling up new ones. `Ctrl+click` on `file:line` in its output opens the place.
- Your own tasks go in `.vyron/tasks.toml`, before the others; a task in the `build` or `test` group becomes the one of `Ctrl+Shift+B` or of the tests:

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run or other
```

### 70 languages

Every file is coloured by its language, recognised from its extension or its name (`Dockerfile`, `CMakeLists.txt`, `Jenkinsfile`, `.env.local`): Rust, Python, JavaScript, TypeScript, C, C++, C#, Java, Kotlin, Scala, Groovy, Go, Swift, Objective-C, Dart, PHP, Ruby, Crystal, Elixir, Erlang, Haskell, Elm, OCaml, F#, Gleam, Clojure, Lisp (Common Lisp, Scheme, Racket, Emacs Lisp), Lua, Zig, Odin, Nim, Mojo, Julia, R, Perl, Fortran, Pascal, Ada, COBOL, Visual Basic, Haxe, Solidity, assembly, VHDL, Verilog, SQL, Prisma, GraphQL, Protocol Buffers, HTML, XML, SVG, Vue, Svelte, Astro, CSS, Markdown, LaTeX, JSON, YAML, TOML, INI and `.env`, Dockerfile, Makefile, CMake, Nix, Terraform (HCL), Shell, PowerShell, Batch, Vim script, HTTP, RYTHME — and, for games, **GDScript** (Godot), **GLSL** (and Godot shaders), **HLSL** (Unity, Unreal) and **WGSL** (WebGPU). Keywords, types, functions and their parameters, strings with their interpolations, comments over several lines, attributes and decorators each have their colour, and `Ctrl+/` comments a line in the language's own way. A Markdown code block takes the colours of its language.

### Language servers

A language server reads your code like the compiler does. VYRON starts one for each project as soon as you open a file: rust-analyzer for Rust, Pyright for Python, clangd for C and C++, gopls for Go, typescript-language-server for JavaScript and TypeScript, and about twenty more (Java, C#, Kotlin, Swift, PHP, Ruby, Dart, HTML, CSS, JSON, YAML, TOML, Bash, Markdown, Rythme…).

- **Live errors**: a wave under the text, the message at the end of the line, the count in the status bar. The *Problems* panel (`Ctrl+Shift+M`) sorts them by file; a click goes there. `F8` goes to the next one.
- **Suggestions** as you type (or `Ctrl+Space`), with the documentation beside them; `Enter` or `Tab` inserts, and the first parameter is selected, ready to be replaced. The signature of the call shows on `(`.
- **Inlay hints**: what the server worked out is written in grey in the text — the type of a variable, the names of the parameters of a call (`add(left: 1, right: 2)`) — without being added to the file; they come back when the typing pauses. `editor.inlay_hints` turns them off.
- **Go to the definition**: `F12` or `Ctrl+click`; **to the type** of a variable from the menu of a right click; **to the implementations** of a trait, an interface or an abstract method: `Ctrl+F12`. **Every use**: `Shift+F12`. **Calls**: `Shift+Alt+H` lists the functions that call the one at the caret, each call at its line; *Show Outgoing Calls* lists those it calls. **Rename everywhere**: `F2`. **Format**: `Shift+Alt+F`, or at each save (*Format on save* in the preferences; with no server ready, the file is saved as it is); *Format Selection* formats only the selected lines; **Organize Imports**: `Shift+Alt+O`, with the servers that offer it (TypeScript, Go, Python with Pylance…). **Semantic highlighting**: the server says what each name is, and parameters, fields, types and macros keep their color wherever they are used (*Semantic highlighting* in the preferences). **Places of a symbol**: the caret on a name lights its other places, as the server knows them (not the comments, not the strings), framed where it is given a value. **Help on a symbol**: rest the mouse on a name, or `Ctrl+I`.
- **Go to Symbol** (`Ctrl+R`): the functions, types, fields… of the file, in its order and indented; type a few letters, `Enter` goes there. **In the whole project** (`Ctrl+T`): the language server searches as you type, files not open included.
- **Outline** (*View › Show Outline*, in the right sidebar): the functions, types, fields… of the file as a tree, each with its icon and its line; the one of the caret is lit and kept in view, a click goes there. It is asked again of the language server when the typing pauses. The breadcrumbs end with the symbols the caret is in (`shop.py › Basket › add`), and a click on one goes there too.
- **Code actions** (`Ctrl+.`): what the server offers at the caret or for the selection, the fixes of the problems there first: import a name, add a missing `;`, extract a function, organize imports… Its changes are applied, as one step to undo in each file.
- **Back and forward** (`Alt+←`, `Alt+→`; `Ctrl+-`, `Ctrl+Shift+-` on macOS; or the side buttons of the mouse): after a definition, a symbol, a line, another file, a click further down, back to where the caret was. Typing is not a jump.
- When the server of a language is not installed, the status bar says so; a click shows what to install, with the command to copy or to run right away in the terminal.

### JSON, with no server

VYRON reads JSON itself, with nothing to install. A file crammed on one line (an API response, a log) opens with a banner: **Format** spreads it out, one key a line; **Open as a table** shows it in the Data Viewer. `Shift+Alt+F` formats (keys in their order, numbers and strings as written, comments of `tsconfig.json`, `.jsonc` and editor settings kept), *JSON: Minify* puts it back on one line, and undo takes either back in one step. Mistakes show as you type, where they are and in plain words: a missing comma, `True` or `undefined`, single quotes, a key without quotes, a comma too many, a key given twice (a warning: only the last counts). The breadcrumbs end with the path of the value under the caret (`users[3].address.city`); a click copies it, like *JSON: Copy Path*. Keys have a colour of their own. Each file keeps its own indentation, read from its lines (*Detect indentation* in the preferences).

### Extensions

- **The Extensions view** (the puzzle piece icon, or *Tools › Extensions*): those installed, each with its permissions, a switch to enable it and a button to uninstall it; then the catalog that comes with VYRON (identifier case, Base64 / URL / HTML, text statistics), installed in one click, without a network.
- **Each extension is a WebAssembly module isolated in a Wasmtime sandbox**: no files, no network, no clock, no process; only what its permissions grant (read or change the text of the editor, read the files of the project, show a message), asked for before installing. A budget of work and memory stops it if it runs away.
- **A SHA-256 fingerprint** of each extension is kept when it is installed: modified on the disk afterwards, or copied without being installed, it is turned off and runs no more until it is installed again.
- **Its commands are in the palette**, on the selection, or on the word at the caret.
- **Install from a folder**: an `extension.toml` and its `.wasm`. The official Rust SDK (`crates/vyron-extension-sdk`, no dependency) and the extensions of the catalog (`extensions/`) are examples; `scripts/build-extensions.sh` builds them.

### Code Timeline (phase 9, the first exclusive)

`Ctrl+Alt+T` (or a right click on a tab or a file of the explorer) opens the story of the file: the Git commits that changed it, even through its renames, and every save, kept on this computer (the last 60 of each file; *Preferences › Files › Local history* to go without). Everything is lined up, with the size of each version above it. Pick a version with the mouse or ← → to see what changed since, or since the one before; “Put this version back” brings it into the editor, as one step that Undo takes back.

### Dependency Guardian

`Ctrl+Alt+G` (or *Tools › Dependency Guardian*) reads the manifests of the project and their lock files — Cargo (workspaces included), npm, Python (`requirements.txt`, `pyproject.toml`, Poetry, uv) and Go — and lists each dependency with the version really used; a click on its name opens the manifest at its line. “Check online” asks the registries (crates.io, npm, PyPI, the Go proxy) for their latest version and [OSV.dev](https://osv.dev) for the known vulnerabilities of the versions used, with their severity and the version that fixes them. Only names and versions leave, never the code. An update that may break the code (`1.x` → `2.0`, `0.3` → `0.4`) is in orange. **Export the SBOM** writes `sbom.cdx.json`, the software bill of materials in **CycloneDX 1.6**: each dependency with its package URL (`pkg:cargo/…`, `pkg:npm/…`, `pkg:pypi/…`, `pkg:golang/…`) and, after a check, its known vulnerabilities with their fix — ready for Dependency-Track, GitHub, GitLab or Grype, and for what the European Cyber Resilience Act asks.

### Code Radar

`Ctrl+Alt+R` (or *Tools › Code Radar*) reads the whole project and gathers the notes left in comments — `TODO`, `FIXME`, `HACK`, `XXX`, `BUG` — with who wrote them and when, from `git blame`; “Oldest first” sorts them from the most forgotten to the newest. The word must open the comment (`// TODO: …`, `# FIXME …`): a mention in the middle of a sentence or in a string does not count. The **Secrets** tab looks for keys and tokens forgotten in the code (AWS, GitHub, GitLab, Slack, Stripe, Google, OpenAI, Anthropic, Hugging Face, npm…), private keys, passwords in an address or in clear; only their first characters are shown, and a secret in a file tracked by Git is flagged: it is in the history, it must be revoked.

### Hotspots

*Tools › Hotspots* draws the project as a heat map: each code file is as big as its number of lines, and as red as it was changed often in Git during the chosen period (30 days, 90 days, a year). Files are grouped by folder (by crate or package in a workspace). “Look here first” ranks those both big and often changed: where bugs hide, and the code to simplify and test first. A click opens the file.

### Project Graph

`Ctrl+Alt+P` (or *Tools › Project Graph*) reads the code — `mod` and `use` in Rust (from one crate of the workspace to another too), `import`, `export … from` and `require` in JavaScript and TypeScript, `import` and `from … import` in Python, the packages of the module in Go, `#include "…"` in C and C++ — and draws the project as a graph: each file is a dot, as big as its lines, coloured by its folder, linked to the files it uses. Forces lay it out on their own; drag to move, scroll to zoom. Picking a file (click or search) shows what it uses and what uses it; a double-click opens it. “Folders” groups the graph by folder. Import cycles (in JavaScript, TypeScript, Python, Go and C, where they cause trouble) are listed and drawn in red.

### Project Memory

`Ctrl+Alt+M` (or *Tools › Project Memory*) keeps what the team should know about the project: notes, decisions and warnings, for the whole project or pinned to a line of code (`Ctrl+Alt+K` pins a note to the line of the caret). A pinned entry shows at the end of its line; a click opens it. It follows its line as you write above it, and finds it again by its text when the file changed elsewhere. Everything is written in `.vyron/memory.json`, readable, to commit to share it; the file is read again when it changes (after a `git pull`). The assistant and the agent read the decisions and warnings before they answer.

### Visual Pipeline

*Tools › Visual Pipeline* reads the continuous integration of the project — the workflows of GitHub Actions (and those of Forgejo and Gitea, written the same way) and `.gitlab-ci.yml` — and draws it as a graph: each job is a card, with where it runs and its matrix (`×5`), linked to the jobs it waits for (`needs`, or the stages of GitLab, a column for each stage). Picking a job shows its steps, its condition (`if`, `rules`), the workflow it calls; “Open in the file” goes to its line.

For a repository on GitHub, the window also shows the last run of the workflow on the current branch: how it went, its commit, a link to GitHub, and on each card how the job went (the worst of the runs of its matrix) and how long it took; the panel of the job lists each run with a link to its log. While it runs, it is read again every 30 seconds. Public repositories need nothing set up; for a private one, set `GITHUB_TOKEN` (or `GH_TOKEN`) before you start VYRON.

### Regex Lab

*Tools › Regex Lab* tries a regular expression as you write it, on the selection or on the open file (or any text pasted in): the matches are highlighted in the text, each one is listed with its line, its column and its groups (named or not, and those that took no part), and a replacement (`$1`, `${name}`) is previewed on the whole text. The flags `i`, `m`, `s` and `x` are buttons. The *Explanation* tab reads the expression piece by piece, in words (“capture group 1 “year”: exactly 4 times: a digit”); the *Code* tab writes it for Rust, JavaScript and Python, ready to copy. *Find in the File* hands it to the search bar, flags included. The syntax is that of the search of VYRON (the `regex` crate): no lookaround and no backreference, in exchange for a search in linear time, whatever the text.

### HTTP client

The `.http` and `.rest` files — the format of REST Client and of the IDEs of JetBrains — are colored, and each request has a **Send** pill at the end of its line (or `Ctrl+Alt+Enter` at the caret). The response shows in the **HTTP** tab of the bottom panel: its status, its time and size, the body (JSON indented and colored), the headers, the request as it was sent; it can be copied, opened in a tab, sent again, or copied as a `curl` command. The requests sent are kept in a list.

Variables (`@host = …`, `{{host}}`) are filled in, and so are the environments of `http-client.env.json` (with `http-client.private.env.json` over it, for the secrets to keep out of Git; `$shared` in every one), `{{$uuid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt 1 100}}`, `{{$processEnv NAME}}`, and a body read from a file (`< ./body.json`, or `<@` to fill in its variables). A request may use the response of another, named with `# @name login`: `{{login.response.body.$.token}}`, `{{login.response.headers.Location}}`. If it was not sent yet, it is sent first.

### Code Tours

`Ctrl+Alt+O` (or *Tools › Code Tours*) lists the guided tours of the project: walks through its code, step by step, to welcome someone new or to explain how a feature works. Taking a tour opens the file of each step, selects its line, and shows in a card over the editor what to know about it (in Markdown), with the progress, *Previous* and *Next*. To write one, give it a title, then put the caret on a line and add it (`Ctrl+Alt+J`), with a title and a description; a step can be edited or removed while the tour is taken. Tours are written in `.tours/`, in the format of CodeTour (those of `.vscode/tours/` open too), to be shared by Git; each step keeps the text of its line, and finds it again when the code moved above it.

### Performance Observatory

`Ctrl+Alt+E` (or *Tools › Performance Observatory*) runs a command of the project — its build, its tests, a script; the tasks found are offered — and measures it with every process it starts, four times a second: the processor (in percent of one core) and the memory, drawn as charts while it runs, what is read and written on the disk, and at the end the costliest operations, with their processor time, their peak memory and when they ran (for a Rust build, each `rustc` and the crate it compiles). Each run is compared with the previous run of the same command (`+12 %` duration, `−5 %` processor time…), and the runs of the session stay at hand. *Stop* stops the command and everything it started.

### Build Flow

`Ctrl+Alt+U` (or *Tools › Build Flow*) draws a Rust build on a line of time: each crate on its line, analysis light and code generation dark, build scripts in orange, and under it how many crates compiled in parallel (and those ready, but waiting for a free job). The **critical path** — the chain of crates that decides the total time — is outlined in red. Clicking a crate shows what it waited for, what it let start, the chain that leads to it and the time spent waiting for a free job. Hints say how to build faster: the crate to split, code generation that dominates, build scripts that take too long, idle Cargo jobs. Build from the window (debug, release or tests, with `--timings`), or open the last report of `cargo build --timings` of the project or its workspace.

### Parallel Workspaces

`Ctrl+Alt+W` (or *Tools › Parallel Workspaces*) keeps several branches of the project open side by side, each in its own folder (a Git worktree): a feature in progress, an urgent fix, a review. Each workspace keeps **its own tabs**: switching takes you to its folder and brings back the files you had open there, without stashing nor rebuilding everything — each folder keeps its own `target/`. Its card says what it holds: files changed, commits ahead and behind, the last commit. Type a branch name to make a new workspace (a new branch from the one you choose, or an existing one), next to the project as `project-branch`. Files not yet saved? VYRON offers to save them before switching. Removing a workspace deletes its folder; the branch stays.

### Knowledge Map

`Ctrl+Alt+H` (or *Tools › Knowledge Map*) shows who knows which part of the code, from the lines each person wrote or changed in Git — after a year they count half as much. The project is drawn as a map, each file in the colour of the person who knows it best, pale when that knowledge is shared. Beside it: the **bus factor** (how many people would have to leave for more than half of the files to be known by nobody), the files only one person knows, the files whose knowledge is **gone** with people who have not committed for six months (outlined in red), and who knows the file open in the editor — whom to ask. Click a person to light up everything they know.

### Log Lens

`Ctrl+Alt+L` (or *Tools › Log Lens*) makes a log file readable: each entry with its level, its time and its message, whether the log is written as plain text, JSON lines or `key=value` pairs; stack traces stay with the entry they belong to. A histogram shows the entries over time, coloured by level — an incident stands out at once; click a bar to keep only its period. Filter by level or by text, and group **similar messages**: numbers, ids, addresses and quoted values set aside, the ten thousand lines of a log become the few messages that repeat, the most frequent first. **Follow** reads what the file gains as it comes, like `tail -f`. An entry opens in the editor at its line. Log Lens opens the log in the editor, or finds the `.log` files of the project.

### Data Viewer

`Ctrl+Alt+D` (or *Tools › Data Viewer*) shows a CSV, TSV, JSON or JSON Lines file as a table — thousands of rows scroll at once. The separator and the header are guessed, each column gets its kind (numbers, dates, yes/no, text). Click the name of a column to sort it, numbers as numbers (`1 200,50` and `1,200.50` too), and to see what it holds: the cells filled, the different values, the range, the mean, how the numbers spread and the most frequent values. Filter the rows by text; click a cell to read it whole and copy it. JSON that is not a table shows as a tree, each value with its path (`$.server.hosts[1]`) to copy. GeoJSON shows the properties of its features.

### Env Inspector

`Ctrl+Alt+V` (or *Tools › Env Inspector*) puts the `.env` files of the project side by side — `.env`, `.env.local`, `.env.production`, `.env.example`… — with the variables its code reads (Rust, JavaScript, TypeScript, Python, Go, Ruby, PHP, Java, C#, shell, Docker Compose). It says what is wrong, the worst first: a `.env` that Git does not ignore, keys of the example missing from a file, variables read by the code that no file defines, variables no code reads, `${REFERENCES}` to nothing, keys defined twice, quotes never closed. Each finding comes with its fix where one is safe: add the file to `.gitignore`, add the missing keys with the values of the example, make a `.env.example` from the keys in use. Secrets (keys, tokens, passwords) stay masked until you ask; click a key to see each of its values and every line of code that reads it.

### Work Journal

`Ctrl+Alt+A` (or *Tools › Work Journal*) keeps the diary of your days, written down as you work and kept on your computer — nothing is sent anywhere. Each minute spent changing a file, each save, each task run, your notes, and your Git commits (those signed with your address, across every branch). The last four weeks show as a bar a day; click one to see its time of editing, its first and last minute, the files you spent most time on, its commits, its tasks and its notes, with the days in a row. The stand-up is written for you — what you did last time, then today with your notes — ready to paste in the channel of the team; *Copy the week* gives the week in Markdown. Untick *Record my activity* to stop, or *Forget everything* to erase it.

### Code Playground

`Ctrl+Alt+X` (or *Tools › Code Playground*) tries a piece of code at once, without making a project or a file — Python, JavaScript, TypeScript, Rust, Go, Ruby, PHP, shell, C, C++, Java, C#, Swift, Dart or Rythme, with the program already installed on the computer (the list says which ones are missing). `Ctrl+Enter` runs it: what it prints, its errors, its exit code and the time it took (and how long it took to compile) show beside it, and the lines the errors point at are marked in the code. Give it input to read, let it run again as you type, stop it when it runs too long (time limit of your choice; the programs it starts stop too). Opened with text selected, it takes that text and its language; *Open in a tab* turns the try into a document. Each language keeps its last try from one time to the next.

### Unicode Guard

`Ctrl+Alt+I` (or *Tools › Unicode Guard*) reads the whole project for the characters that are not what they look like. Bidirectional controls (*Trojan Source*: the code shown is not the code run) are critical; invisible characters (zero width space, joiners, soft hyphen…) and Cyrillic or Greek letters slipped into a Latin word (a Cyrillic `а` in `pаssword`) are high; no-break and typographic spaces and control characters are low. Each finding shows its place, its code point and name, and its line with the character made visible; a click opens the file there. *Fix* takes the character out or writes the right letter or a normal space, for one finding, a file or all of them; files open with unsaved changes are left alone. Text written in Cyrillic or Greek, a byte order mark at the start of a file and composed emoji are not reported.

### Test Radar

`Ctrl+Alt+Q` (or *Tools › Test Radar*) runs the tests of the project with the command it finds (`cargo test`, `pytest`, `go test`, Jest, Vitest) or yours, and reads them as they pass. Each run is kept on your computer (the last 60): a strip shows them, green for what passed and red for what failed, and each test has its history in dots. It points out the test that **just broke**, the **flaky** one (it passed and failed on the same code — same commit, same changes — or keeps changing) and the **slowest** (median time, from pytest, Go, Jest and Vitest). Pick a test to see how often it failed and its last failure; a click on a `file:line` of the failure opens it in the editor. If the command gives no test (the project does not build), the end of its output shows.

### Color Studio

`Ctrl+Alt+C` (or *Tools › Color Studio*) gathers in one palette every colour written in the code of the project: `#hex`, `rgb()` and `hsl()` in style sheets, components (Vue, Svelte, JSX…) and code, and `from_rgb()` in Rust; IDs like `#main` and issue numbers like `#123` are not taken for colours. Sort the palette by use or by hue; pick a colour to see where it is written (a click opens the file), its value in hex, rgb and hsl to copy, and its contrast on white, on black or with another colour of the palette, graded **AAA**, **AA**, **AA large text** or **fail** by the WCAG. Colours **almost the same** (ΔE under 3: the eye cannot tell them apart) are marked and merge in one click, each written the way it was; the literals a **CSS variable** already names can be written `var(--name)` in the style sheets. The **Contrast** tab lists the CSS rules that write text on a background (variables resolved), the hardest to read first, with a preview. *Copy the palette as CSS variables* gives a `:root { … }`. Files open with unsaved changes are left alone.

### Changelog Writer

`Ctrl+Alt+Y` (or *Tools › Changelog Writer*) reads the commits since the last Git tag (or the one you pick, or since the first commit) and sorts them into the parts of a changelog: breaking changes, added, fixed, performance, changed, removed, security, deprecated, documentation, dependencies. Conventional commits (`feat:`, `fix(scope):`, `feat!:`, `BREAKING CHANGE`) are understood; the others are sorted by their first word, in English, French or Spanish (*Add…*, *Corrige…*, *Elimina…*); maintenance (tests, CI, chores) is left out unless ticked. Untick a commit to leave it out. The **next version** is worked out by Semantic Versioning (something breaks: major, or minor before 1.0; new features: minor; fixes: patch) and stays editable. The Markdown follows *Keep a Changelog*, with the scope in bold, links to the commits and to the issues named (`#12`) on GitHub, GitLab or Codeberg, and the contributors; copy it, or add it on top of `CHANGELOG.md` (under an *Unreleased* part if there is one).

### Repo Weight

*Tools › Repo Weight* (or the command palette) shows what makes the Git repository heavy, its **whole history** counted: a file deleted two years ago is still downloaded by every clone. You see what `.git` takes, what every version of every file takes, what the deleted files still weigh, the loose objects; then the heaviest files with all their versions, the commit that added them and the one that deleted them (filters: deleted, binary, built or downloaded), and what each kind of file and each top folder weighs. The **advice** says what to do and how much it could save: rewrite the history for big deleted files (`git filter-repo`), take out a committed `node_modules` or `target`, put big binaries in Git LFS, take out of the index what `.gitignore` leaves out, pack the loose objects with `git gc` — which runs from the window and says what it saved. The commands that rewrite the history are copied, never run for you.

### Port Monitor

*Tools › Port Monitor* (or the command palette) lists the TCP ports listening on this computer, with the process behind each (name, pid, command line, folder, memory, how long it has run) and what answers HTTP on it (status, server, page title: Vite, Next.js, nginx…). The project's ports — started in its folder or from VYRON — come first; those **open to the network** rather than to this computer only are flagged. The ports the project's own files ask for (`.env`, `docker-compose.yml`, `package.json` scripts, `vite.config`, `application.properties`, `launchSettings.json`…) are checked against those already taken: a **clash** says which process holds the port, opens the line that asks for it, and finds the next free port (copied). Open a port in the browser, copy its address, stop its process (after confirming). Live, the list updates by itself. Linux reads `/proc`, macOS `lsof`, Windows `netstat`.

### Database Studio

*Tools › Database Studio* (or the command palette) opens the project's databases without leaving the editor: the **SQLite** files it finds in the project (by their header, whatever their name) and the `postgres://`, `mysql://` and `mariadb://` addresses of its `.env` files, or any database you type — a file, a **PostgreSQL** server or a **MySQL / MariaDB** one. On the left, the tables and views with their number of rows. **Data**: the rows by pages of 200, filtered by a `WHERE` condition, sorted by clicking a column; double-click a cell to change it, click the number of a row to delete it, then apply it all **in one transaction** — the SQL is shown first and nothing is half done if the database refuses (a foreign key, a constraint). **Structure**: columns, types, primary and foreign keys, indexes. **SQL**: an editor with history (`Ctrl+Enter`), several statements at once, results exported as CSV, JSON or `INSERT`, and the **query plan** with the tables read whole pointed out. **Relations**: the tables and their foreign keys drawn. The **AI** writes the SQL from a sentence (with the schema of the database), explains a query, and says why it is slow and which index to create. **Read only** is ticked to start with, the safe way to look at a production database; a statement that would touch every row (`UPDATE` or `DELETE` without `WHERE`) or destroy data (`DROP`, `TRUNCATE`) asks for confirmation. Passwords are hidden wherever an address is shown. The connection to a server is **encrypted (TLS)** whenever the server can, and its certificate checked whenever it can be; the real state — *encrypted, server verified*, *encrypted, server not verified* or *not encrypted* — is asked of the server and shown beside the address. `?sslmode=require` refuses any connection in clear, `?sslmode=verify-full` any connection not verified, `?sslmode=disable` turns encryption off, and `?sslrootcert=/path/ca.pem` checks the server with your host's authority (RDS, Azure, Aiven…). PostgreSQL, MySQL and MariaDB are tried against real servers at every change, encryption included.

**Compare** sets the schema against another database — development against production, before and after a branch, even SQLite against PostgreSQL: the tables, columns, types, `NULL`s, defaults and indexes that differ, and the **migration SQL** that brings one to the other, written for its engine, each change that loses data marked; it is copied, or opened in the SQL tab to be read then run. The other database is only ever opened read only. **Audit** reads 200 rows of each table (or 2,000, 20,000, or all of them, as you choose) and finds the **personal data** under the GDPR (e-mails, phone numbers, IP addresses), **passwords in clear** or hashed with MD5 or SHA, **card numbers** (checked with Luhn), IBANs and **tokens stored as is**, a connection with every right, a connection not encrypted or a server not verified, tables without a primary key and foreign keys without an index — each with its severity and the fix, values always masked; nothing leaves the machine unless you ask the **AI** how to protect the data (hashing, encryption, a role with limited rights, retention), and it then only gets the masked report.

### Security Scanner

*Tools › Security Scanner* (or the command palette) reads the project's own code for weaknesses, with rules for Python, JavaScript and TypeScript, PHP, Ruby, Go, Rust, Java, Kotlin, C#, HTML templates, Dockerfiles, `.env` files and GitHub Actions workflows: **injections** (SQL built from strings, commands run through a shell, `eval`), HTML written without escaping (XSS), dangerous **deserialization** (`pickle`, `yaml.load`, `BinaryFormatter`…), **weak cryptography** (MD5, SHA-1, ECB, DES, RC4) and predictable randomness for tokens, TLS certificates not checked, **JWTs** accepted without a signature, CORS open to every site, cookies without `Secure`/`HttpOnly`, CSRF turned off, file paths and addresses taken from the request (path traversal, SSRF, open redirect), XML external entities, `curl … | sh`, containers running as root or unpinned, issue titles injected into workflows, and **secrets** written in the code. **Infrastructure as code** is read too: in Docker Compose and Kubernetes, privileged containers, the Docker socket mounted, the host's network or processes shared, root or privilege escalation, databases published on every interface, unpinned images and passwords in clear; in Terraform, ingress open to `0.0.0.0/0`, public buckets and databases, encryption turned off; in GitHub Actions, `write-all` permissions, third-party actions not pinned to a commit, secrets printed in logs, and a pull request's code checked out by `pull_request_target`. Each finding gives its **CWE** (a click opens it), its category of the **OWASP Top 10** and how to fix it; a **score from A to F** sums up the project, tests and examples counting less, and the findings filter by severity, category, file or rule. The **AI** explains a finding in its context (real problem or false positive) or **proposes a fix**, shown as a diff and applied only when you choose. The report is saved as **SARIF** (`security.sarif`, for GitHub Code Scanning, GitLab, Azure DevOps) or copied as Markdown. A `nosec`, `NOSONAR` or `vyron-ignore` comment leaves a line out.

### Decoder

*Tools › Decoder* takes the layers of encoding off a pasted text, one by one and on its own: URL encoding, **Base64** and Base64URL, hexadecimal, HTML entities, Unicode escapes (`\u0041`, `\x41`). Each layer can be copied or become the new input, and the text can be encoded in each of these formats. A **JSON Web Token** found anywhere in the text (a cookie, an `Authorization` header, a URL) is read: header, claims, dates, and what is wrong with it is flagged (no signature, expired, not valid yet, no expiry, shared secret between services). A **hash** is recognised (MD5, NTLM, SHA-1, SHA-256, SHA-512, bcrypt, Argon2, scrypt, crypt, PBKDF2) with what it is worth for storing passwords, a 10- or 13-digit number is read as a date, and the MD5, SHA-1, SHA-256 and SHA-512 of the text are worked out. Everything is worked out on your machine; only the **Explain (AI)** button sends the text to the model, which says what it holds, whether it exposes something sensitive and how to protect it.

### Web Security Check

*Tools › Web Security Check* loads the address of a site of yours once, as a browser would, following its redirects; nothing more than an ordinary visit is sent, and it works on `localhost` during development. It checks **HTTPS** and the redirect from `http://`, **HSTS** and its lifetime, the **Content-Security-Policy** and its weaknesses (`'unsafe-inline'` without a nonce, `'unsafe-eval'`, sources too wide, `object-src` left open, Report-Only), framing protection (`frame-ancestors` or `X-Frame-Options`), `nosniff`, `Referrer-Policy`, `Permissions-Policy`, `Cross-Origin-Opener-Policy`, **CORS** (is an unknown origin let in, with credentials?), the `Secure`, `HttpOnly` and `SameSite` flags of each **cookie** (stricter for session cookies) and the **versions** the server gives away. A **score from A to F** sums it up, and the **configuration that fixes it** is written for nginx, Apache, Caddy, Express (helmet) or a `_headers` file (Netlify, Cloudflare Pages), the server being guessed from the answer. The **AI** explains what each problem exposes visitors to and in which order to fix them. Only check sites you run or are allowed to test.

### Secret History

*Tools › Secret History* reads **every commit of the Git history**, on every branch, and finds the keys, tokens and passwords a commit once added — above all those **deleted from the code since**, which still live in every clone and every fork and must be revoked, not only erased. Each secret shows what it is (AWS key, GitHub token, private key…), only its first characters, the file, the line and the commit that brought it (author, date, summary); one click opens it if it is still in the code. The **AI** explains how to revoke and replace each key with its service and check its logs, and the **cleanup plan** (`git filter-repo --replace-text`, then a force push) is copied in one click.

### Threat Model

*Tools › Threat Model* does a security workshop's work in a minute: VYRON sums up the project — languages, manifests, containers, the **routes** it serves (Express, Flask, FastAPI, Django, Spring, Laravel, actix, Rocket, Go…), the files touching authentication, sessions, uploads, the system or cryptography, and what the Security Scanner found — with **secret values masked**, and the **AI** writes its **STRIDE** threat model: each threat with its part of the system, its severity and a concrete **defence**, leading to its line when a file is named. A grid shows the six families (a click shows one alone), what was sent can be read, and **THREAT_MODEL.md** is saved as the team's checklist.

### Game Studio

*Tools › Game Studio* recognises the engine of the project — **Godot**, **Bevy**, **macroquad**, **LÖVE**, **Phaser**, **Pygame**, **Unity** or **Unreal** — and runs the game in the terminal with one button (or opens the engine's own editor). The **scenes** of a Godot project read as trees of nodes, with their type, their script (a click opens it) and the scenes they instance; the input actions of `project.godot` are listed. The **assets** — images, sounds, 3D models, fonts, maps — are shown with their size, their pixels and a thumbnail; those whose name appears in no script and no scene are flagged **unused**. The **sprite sheet animator** plays a sheet once its columns and rows are given, at the speed chosen, without running the game. **New game** writes a small complete platformer (run, jump, catch stars) for Godot 4, macroquad, LÖVE, Phaser 4 with Vite, or pygame-ce, ready to run, and opens it. The **AI game designer** knows the engine, the scenes, the scripts and the assets: describe a mechanic (a double jump, patrolling enemies, a high score table) and it writes it in the language of the engine, saved as a file of the game in one click; it also suggests ideas, improves the game feel and plans the levels.

### Security Lab

*Tools › Security Lab* audits your own web site in one click, more simply than a penetration testing suite and without its attacks. It visits the site's pages as a browser would — **GET only**, never leaving its origin, never following a log-out or delete link, no attack payload — and reads every answer: **secrets** and passwords that leak, **debug errors**, CORS too open, **mixed content**, password forms sent in clear or by GET, POST forms without a **CSRF** token, cookies without `Secure`, `HttpOnly` or `SameSite`, missing **CSP**, HSTS, framing protection and `nosniff`, third-party scripts without **SRI**, versions given away, **source maps**, internal addresses, talkative comments, server errors. It also asks for the files that should never be public: `.git`, `.env`, SQL dumps, configuration backups, `.aws/credentials`, `.htpasswd`, status pages, and whether `security.txt` exists. Each issue comes with its **severity**, **CWE**, **OWASP Top 10** category, the pages it was seen on and **how to fix it**; a **grade from A to F** sums it up. The **site map** shows the pages as a tree, the **history** lists every request and its answer — one click sends it again in VYRON's **HTTP client** to change and replay it — and **Compare** shows two answers line by line. **Tokens** collects the values of a session cookie (or takes pasted ones) and measures their randomness: sequential, repeated or too short tokens are flagged. **Report** writes it all in Markdown, and the **AI** explains how to fix each issue in your code and server configuration, never how to exploit it. A site that is not on this computer or its network is only visited once you tick that it is yours or that you have written permission to test it. If you have no use for security tools, turn off `layout.security_tools`: Security Lab, Security Toolkit, Security Scanner, Web Security Check, Decoder, Secret History and Threat Model leave the menus and the palette.

### Security Toolkit

*Tools › Security Toolkit* gathers the everyday tools of a security distribution such as Kali, simpler and always on the side of defence. **Ports** scans your machine or server with full TCP connections, a few at a time (the 100 most common ports, a range, or a list), shows the service behind each open port and what it says of itself (its **banner**), and tells which should not be reachable from the network — Telnet, FTP, SMB, VNC, an unencrypted Docker API, databases, remote desktops, Kubernetes, etcd, development servers and consoles — with what to do. **HTTPS / TLS** checks a server's certificate (trusted or not, days left, chain, key size, SHA-1 signatures, self-signed), the protocol and cipher agreed, and which versions it accepts, **TLS 1.0 and 1.1** included, asked with a greeting of their own. **DNS & e-mail** reads a domain's addresses, name and mail servers, **SPF** (its policy, its count of lookups), **DMARC**, **DKIM** keys under the usual selectors, **CAA**, **MTA-STS**, TLS-RPT and whether its answers are signed (**DNSSEC**): whether someone can send e-mail in its name, and the records that fix it. **Subdomains** lists the names under a domain that public **certificate logs** give away (crt.sh, Cert Spotter) and which still answer. **Passwords** measures a password against what guessing programs try first — common passwords in three languages, a word and digits, sequences, keyboard rows, repeats, years — with the time to guess it offline and online, and checks whether it **leaked** with Have I Been Pwned without it ever leaving the computer (only five characters of its SHA-1 are sent); it makes passwords and **passphrases** at random, and is never saved nor sent to the AI. **Hashes** recognises a hash (MD5, SHA, NTLM, bcrypt, Argon2, scrypt, crypt, phpass, JWT…) and says whether it is fit to store passwords, and computes the **checksums** of a file or text (MD5, SHA-1, SHA-256, SHA-512) against the one expected. **E-mail headers** reads the headers of a doubtful message (“Show original”): the route of the servers and how long it waited in each, the SPF, DKIM and DMARC results of the receiving server, and the signs of phishing — replies that go to another domain, a display name that imitates another address, a domain written with look-alike letters. **Keys & certificates** reads what is pasted or opened (PEM, DER, .pub, authorized_keys): certificates with their names and dates, public and SSH keys with their size, and above all a private key left without a passphrase, whose content is never shown to the AI. **Attack traces** reads a server's logs (`auth.log`, `secure`, nginx, Apache or Caddy access logs, up to their last 32 MB): passwords tried in bursts on SSH, a login that succeeds after many failures, robots looking for `.env`, `.git` or backups — and whether the server handed them over —, SQL injection, path traversal, command injection and Log4Shell attempts, and the scanners that name themselves; the addresses are ranked, and the UFW, nftables and fail2ban rules that block them are written out, never with a local or private address. Each finding comes with its advice, and the **AI** explains how to fix it — firewall, service configuration, DNS records — never how to attack. Ports of a machine other than this one are tried only once you tick that it is yours or that you may test it.

### Spell checker

The words of prose are checked in **French, English and Spanish** as you write: all of Markdown and text files, and the comments and sentences of code; identifiers, addresses and code are left alone. A word spelled wrong gets a dotted underline; a **right click** offers what it may have meant, in the language of its line first, and **Add to dictionary** keeps your own words (`dictionary.txt` next to the settings). In Markdown and text files, **autocorrect** fixes obvious typos as you type — one letter extra, missing or swapped — after a space or punctuation, and Ctrl+Z brings the word back. The command *AI: Proofread Spelling and Grammar* (AI menu or right click) corrects spelling, grammar and punctuation of a selection or a file. The languages follow the interface (and English) unless you tick others in *Settings › Editor*; `editor.spell_check` and `editor.autocorrect` turn each off.

### Language and AI at first sight

The welcome page and the status bar show the **language** of the interface — French, English or Spanish, one click to change it — and the **AI** that helps everywhere: free and without a key by default (Pollinations), one click to choose another, on your own machine (Ollama, LM Studio) or paid (OpenAI, Anthropic, Mistral, Groq, OpenRouter… 26 providers).

### Model Studio

*Tools › Model Studio* helps make, train and understand AI models. **Model** reads a model file without running it — **safetensors**, **GGUF**, PyTorch (`.pt`, `.bin`), pickle, **ONNX**, Keras — and gives its format, parameters, layers, architecture, number types, blocks of tensors and metadata; above all, it reads what a **pickle** would call when loaded and says whether that is data only, the usual PyTorch calls, or **dangerous code** (`os.system`, `eval`, `subprocess`…). **Memory** works out the memory needed to **run** a model (weights and KV cache, with grouped attention) in eight precisions from FP32 to 4-bit, and to **train** it fully, with **LoRA** or **QLoRA**, against this computer's memory. **Data** checks a dataset before training — chat `messages`, prompt/completion, instructions, plain text or CSV with labels: invalid lines, mixed shapes, empty examples, **duplicates**, unknown roles, missing answers, examples longer than the context, the spread of lengths, **personal data** (emails, phones, cards, IBANs, keys) and the examples **shared with the validation set**; every line number opens the file there. **Training** draws the curves of a run (`trainer_state.json`, Lightning or Keras CSV, JSONL logs) and diagnoses **overfitting**, divergence, plateaus and NaN. **New project** makes a ready-to-run project: an **Ollama** Modelfile (built with `ollama create` in one click), **LoRA** fine-tuning with Transformers and PEFT, a **PyTorch** training loop saving safetensors, or a **scikit-learn** classifier. The **AI** writes the model card, advises on the dataset and reads the curves.

### Neovim, if you want it

VYRON has its own editor and offers nothing else by itself. But if you live in Neovim, **Preferences › Neovim › Edit with Neovim** (or `Ctrl+Alt+N`) replaces the editor with **your** Neovim, as Neovide does:

- **All your plugins**: VYRON runs your `nvim` (`nvim --embed`) with your configuration (`init.lua`, lazy.nvim, Telescope, LSP, Treesitter, cmp…), the same as in Neovide and the terminal; `NVIM_APPNAME` picks another one. Plugins get the clipboard (`"+y`, `unnamedplus`) without `xclip` or `pbcopy`, and the `FocusGained` / `FocusLost` events.
- **As smooth as Neovide**: each window of Neovim is a grid of its own (`ext_multigrid`); it slides when it scrolls, glides when the layout changes, and the floating windows of plugins come above with a shadow (and the transparency of `winblend`).
- **The cursor**: four corners pulled by springs, the leading ones faster: it stretches into a trail; `railgun`, `torpedo`, `pixiedust`, `sonicboom`, `ripple` and `wireframe` effects.
- **Neovide compatible**: `g:neovide` is set before your configuration, and the `g:neovide_*` settings it gives apply (`neovide_scroll_animation_length`, `neovide_cursor_animation_length`, `neovide_cursor_trail_size`, `neovide_cursor_vfx_mode`, `neovide_floating_shadow`, `neovide_padding_*`, `neovide_scale_factor`, `neovide_fullscreen`, `neovide_hide_mouse_when_typing`…), as do `guifont` and Neovide's `config.toml` (font, `neovim-bin`).
- **Everything Neovide does**: a Neovim already running elsewhere (`nvim --listen`, a socket or `host:port`, as `neovide --server`: quitting only detaches), Neovim inside WSL on Windows (`neovide --wsl`), the commands `:NeovideFocus` and `:NeovideConfig` and the API `neovide.quit` / `neovide.focus_window` / `neovide.set_ime`, `neovide_theme` (`auto` follows the look of VYRON), `neovide_profiler`, `neovide_refresh_rate`, `neovide_no_idle`, `neovide_scroll_animation_far_lines`, `neovide_input_ime`, `'mousemoveevent'` for the hover popups of plugins, and every family of `guifont` and `guifontwide` as fallbacks. What egui cannot draw yet: ligatures, color emoji, blur behind floats and window transparency.
- **Inside VYRON**: the explorer opens files in Neovim and follows its current buffer, the status bar shows its mode, and closing the window lets Neovim ask what to do with unsaved buffers.

### Help everywhere

- **`F1` opens the guide**: every feature explained simply, topic by topic (first steps, writing, several carets, finding, understanding the code, Git, terminal, comfort), with the shortcuts as they are set on your computer and a “Try it” button on each line.
- **Every shortcut**, searchable by name or by key (“F2”, “rename”).
- Tooltips on the buttons, explanations in the empty panels, tips on the welcome screen, and an “F1: help” reminder in the status bar.

### The colors of the code

Code is colored for 23 languages (Rust, Python, JavaScript / TypeScript, C / C++ / C#, Java, Kotlin, Swift, Dart, Go, PHP, Ruby, HTML, CSS, SQL, TOML, JSON, YAML, Markdown, shell, RYTHME…), in JetBrains Mono, with **37 kinds of colors**: keywords that declare and keywords that steer, functions where they are defined and where they are called, methods, fields, keys of JSON, YAML and TOML, parameters, new variables, namespaces, constants, numbers, escapes and interpolations inside strings (`{name}`, `${a}`, `$x`, `#{a}`, `%d`), documentation, `TODO`s and links in comments, macros, attributes, lifetimes, tags, and brackets colored by how deep they are. Comments, documentation and parameters are in italics. In Markdown, code blocks take the colors of their language.

Every theme can change each of these colors in its `[syntax]` table (`keyword`, `function_definition`, `parameter`, `interpolation`, `bracket1`…).

On the right, a **minimap** shows the whole file with the names of its sections (`// #region`, `// MARK:`, `#pragma mark`): a click or a drag goes there. Brackets, braces and quotes close by themselves (a selection is wrapped, Enter between two braces opens an indented block). The bracket at the caret is framed with the one that matches it, and the other places of the word under the caret are lit. Indentation guides, a caret that glides, panels that slide. Each of these can be turned off in the preferences (*Commonly Used* gathers the settings changed the most).

### Settings

*Preferences* (`Ctrl+,`) has parts (appearance, editor, files, explorer, comfort, layout, shortcuts) and a search, and every setting shows its key. Everything is also in `settings.toml`, which only keeps what differs from the defaults; a project can have its own in `.vyron/settings.toml`.

- **File nesting** (`${capture}`, `${basename}`, `${extname}`, `${dirname}`): `Cargo.lock` under `Cargo.toml`, `main.js` under `main.ts`, the READMEs and licences under `README.md`. The rules can be edited in the preferences (`explorer.file_nesting.patterns`).

Every push checks the formatting, runs Clippy and the tests (including tests that drive the window: clicks, keys, typing), then builds VYRON for **Linux (x86_64 and ARM), Windows and macOS (Apple silicon and Intel)**. The programs are attached to the run, in *Actions → CI → Artifacts*; the Linux build needs glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 and later).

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
