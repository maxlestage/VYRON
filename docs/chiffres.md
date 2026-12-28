# Les chiffres de VYRON

Mesurés le 28/12/2026 sur le commit `799b08a` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 815 |
| Crates | 41 |
| Lignes de Rust | 522 661, dont 403 789 de code et 118 872 de tests à part |
| `vyron-ui` | 91 626 lignes de code, 22 % du code |
| Fonctions de test | 4 519, dont 121 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 409 |
| `Workbench` | 37 champs ; `Workbench::run` fait 33 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 45 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 51 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 173 | 1 186 | 35 | 4 | 1 | core |
| `vyron-agent` | 20 692 | 8 644 | 294 | 37 | 0 | acp, ai, core, filesystem, git, platform-core, sandbox, security, understand |
| `vyron-ai` | 2 460 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 1 682 | 854 | 29 | 10 | 1 (1 par `thread::spawn`) | core, extensions, platform-core, sandbox, settings, ssh, ui, update |
| `vyron-artifacts` | 1 154 | 399 | 17 | 5 | 0 | core, platform-core |
| `vyron-core` | 25 736 | 6 481 | 252 | 43 | 2 | platform-core |
| `vyron-dap` | 7 310 | 2 949 | 120 | 15 | 6 | core |
| `vyron-database-studio` | 3 942 | 0 | 35 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 2 164 | 0 | 15 | 4 | 0 | net |
| `vyron-editor-view` | 18 338 | 154 | 135 | 50 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 654 | 0 | 85 | 19 | 0 | — |
| `vyron-event-bus` | 268 | 0 | 4 | 1 | 0 | platform-core |
| `vyron-extension-sdk` | 1 240 | 0 | 7 | 4 | 0 | — |
| `vyron-extensions` | 6 956 | 5 115 | 137 | 19 | 1 | filesystem, net, platform-core, update |
| `vyron-filesystem` | 12 086 | 3 932 | 173 | 31 | 3 | core, editor, platform-core |
| `vyron-forge` | 6 130 | 4 417 | 137 | 18 | 1 | git, net |
| `vyron-game-studio` | 2 724 | 0 | 19 | 2 | 0 | core, filesystem, panel |
| `vyron-git` | 24 677 | 11 952 | 376 | 31 | 3 | — |
| `vyron-highlight` | 3 389 | 308 | 37 | 5 | 0 | core, editor |
| `vyron-journal` | 1 082 | 285 | 19 | 5 | 1 | core, security |
| `vyron-lsp` | 3 625 | 1 310 | 29 | 5 | 3 | core |
| `vyron-markdown` | 1 625 | 0 | 4 | 2 | 0 | core, filesystem, highlight, panel |
| `vyron-model-studio` | 4 763 | 946 | 41 | 4 | 0 | core, filesystem, panel, security |
| `vyron-net` | 470 | 0 | 7 | 1 | 1 | — |
| `vyron-nvim-view` | 1 779 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 865 | 512 | 15 | 4 | 1 | — |
| `vyron-panel` | 3 307 | 502 | 18 | 18 | 1 | core, filesystem, forge, git, highlight, settings |
| `vyron-panels` | 25 843 | 869 | 207 | 40 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, journal, markdown, net, panel, security, settings, terminal, understand |
| `vyron-platform-core` | 1 012 | 519 | 18 | 7 | 0 | — |
| `vyron-sandbox` | 1 690 | 673 | 13 | 5 | 0 | — |
| `vyron-security-toolkit` | 6 279 | 1 218 | 63 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 978 | 0 | 67 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 6 149 | 0 | 83 | 6 | 0 | core |
| `vyron-ssh` | 4 941 | 2 615 | 68 | 13 | 5 | core, filesystem, platform-core |
| `vyron-terminal` | 2 026 | 0 | 24 | 4 | 4 | — |
| `vyron-tools` | 44 361 | 3 520 | 336 | 60 | 2 | artifacts, core, deps, editor-view, filesystem, forge, git, journal, markdown, panel, security, settings, understand, workflow |
| `vyron-ui` | 91 626 | 51 805 | 1140 | 190 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, event-bus, extensions, filesystem, forge, game-studio, git, highlight, journal, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, platform-core, security, security-toolkit, settings, ssh, terminal, tools, understand, update |
| `vyron-understand` | 28 823 | 2 423 | 275 | 51 | 0 | core, deps, filesystem, git, highlight, net, platform-core, security |
| `vyron-update` | 2 147 | 1 406 | 31 | 6 | 2 (2 par `thread::spawn`) | net |
| `vyron-workflow` | 5 422 | 3 438 | 91 | 13 | 1 | artifacts, core, filesystem, git, platform-core, sandbox, security |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 10 413 |
| `crates/vyron-git/src/online/take.rs` | 3 481 |
| `crates/vyron-understand/src/test_radar.rs` | 3 258 |
| `crates/vyron-database-studio/src/lib.rs` | 3 209 |
| `crates/vyron-agent/src/tools.rs` | 3 094 |
| `crates/vyron-ui/src/workbench.rs` | 2 947 |
| `crates/vyron-highlight/src/lib.rs` | 2 619 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-git/src/online/copy.rs` | 2 585 |
| `crates/vyron-lsp/src/proto.rs` | 2 498 |
| `crates/vyron-agent/src/aside.rs` | 2 489 |
| `crates/vyron-panels/src/external.rs` | 2 406 |
