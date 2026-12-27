# Les chiffres de VYRON

Mesurés le 27/12/2026 sur le commit `ce1dcc7` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 719 |
| Crates | 36 |
| Lignes de Rust | 416 976, dont 328 009 de code et 88 967 de tests à part |
| `vyron-ui` | 80 792 lignes de code, 24 % du code |
| Fonctions de test | 3 617, dont 63 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 395 |
| `Workbench` | 36 champs ; `Workbench::run` fait 32 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 33 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 40 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 173 | 1 186 | 35 | 4 | 1 | core |
| `vyron-agent` | 16 459 | 6 051 | 220 | 27 | 0 | acp, ai, core, filesystem, git, platform-core, security, understand |
| `vyron-ai` | 2 461 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 1 057 | 442 | 18 | 8 | 1 (1 par `thread::spawn`) | core, settings, ui, update |
| `vyron-core` | 23 322 | 5 929 | 245 | 42 | 2 | platform-core |
| `vyron-dap` | 3 555 | 1 936 | 68 | 7 | 5 | core |
| `vyron-database-studio` | 3 942 | 0 | 35 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 2 164 | 0 | 15 | 4 | 0 | net |
| `vyron-editor-view` | 17 834 | 154 | 132 | 49 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 654 | 0 | 85 | 19 | 0 | — |
| `vyron-event-bus` | 253 | 0 | 4 | 1 | 0 | platform-core |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 562 | 1 747 | 44 | 10 | 1 | net, update |
| `vyron-filesystem` | 10 203 | 2 824 | 149 | 25 | 3 | core, editor, platform-core |
| `vyron-forge` | 5 076 | 3 944 | 122 | 14 | 1 | git, net |
| `vyron-game-studio` | 2 724 | 0 | 19 | 2 | 0 | core, filesystem, panel |
| `vyron-git` | 23 474 | 11 509 | 359 | 27 | 3 | — |
| `vyron-highlight` | 3 036 | 308 | 31 | 5 | 0 | core, editor |
| `vyron-lsp` | 3 589 | 1 231 | 29 | 5 | 3 | core |
| `vyron-markdown` | 1 625 | 0 | 4 | 2 | 0 | core, filesystem, highlight, panel |
| `vyron-model-studio` | 4 763 | 946 | 41 | 4 | 0 | core, filesystem, panel, security |
| `vyron-net` | 289 | 0 | 5 | 1 | 0 | — |
| `vyron-nvim-view` | 1 767 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 865 | 505 | 15 | 4 | 1 | — |
| `vyron-panel` | 2 962 | 469 | 17 | 17 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 19 904 | 0 | 149 | 29 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-platform-core` | 714 | 362 | 13 | 6 | 0 | — |
| `vyron-security-toolkit` | 6 279 | 1 218 | 63 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 961 | 0 | 67 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 5 817 | 0 | 79 | 6 | 0 | core |
| `vyron-terminal` | 1 225 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 32 233 | 434 | 225 | 39 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 80 792 | 45 172 | 1048 | 168 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, event-bus, extensions, filesystem, forge, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, platform-core, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 19 467 | 754 | 173 | 33 | 0 | core, deps, filesystem, git, highlight, net, platform-core, security |
| `vyron-update` | 2 147 | 1 406 | 31 | 6 | 2 (2 par `thread::spawn`) | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 8 391 |
| `crates/vyron-git/src/online/take.rs` | 3 481 |
| `crates/vyron-database-studio/src/lib.rs` | 3 209 |
| `crates/vyron-understand/src/test_radar.rs` | 2 826 |
| `crates/vyron-ui/src/workbench.rs` | 2 802 |
| `crates/vyron-agent/src/tools.rs` | 2 647 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-git/src/online/copy.rs` | 2 585 |
| `crates/vyron-lsp/src/proto.rs` | 2 498 |
| `crates/vyron-panels/src/external.rs` | 2 444 |
| `crates/vyron-highlight/src/lib.rs` | 2 273 |
| `crates/vyron-agent/src/aside.rs` | 2 232 |
