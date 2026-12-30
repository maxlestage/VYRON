# Les chiffres de VYRON

Mesurés le 30/12/2026 sur le commit `6ac973e` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 926 |
| Crates | 45 |
| Lignes de Rust | 602 875, dont 463 466 de code et 139 409 de tests à part |
| `vyron-ui` | 95 925 lignes de code, 20 % du code |
| Fonctions de test | 5 111, dont 146 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 415 |
| `Workbench` | 37 champs ; `Workbench::run` fait 33 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 52 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 56 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 574 | 1 380 | 35 | 5 | 1 | core |
| `vyron-agent` | 24 119 | 10 430 | 325 | 42 | 3 | acp, ai, core, filesystem, git, net, platform-core, sandbox, security, understand |
| `vyron-ai` | 2 460 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 2 036 | 854 | 32 | 14 | 1 (1 par `thread::spawn`) | core, extensions, platform-core, sandbox, settings, ssh, ui, update |
| `vyron-artifacts` | 1 553 | 496 | 23 | 6 | 0 | core, platform-core |
| `vyron-collaboration` | 2 136 | 0 | 6 | 6 | 1 | net, platform-core, update |
| `vyron-container` | 5 166 | 2 272 | 50 | 9 | 1 | core, net, platform-core |
| `vyron-core` | 28 188 | 7 351 | 267 | 48 | 2 | platform-core |
| `vyron-dap` | 8 574 | 3 462 | 133 | 17 | 6 | core, platform-core |
| `vyron-database-studio` | 4 463 | 0 | 38 | 3 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 745 | 510 | 35 | 5 | 0 | — |
| `vyron-deps` | 4 435 | 166 | 31 | 7 | 0 | net |
| `vyron-editor-view` | 18 639 | 213 | 138 | 50 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 654 | 0 | 85 | 19 | 0 | — |
| `vyron-event-bus` | 268 | 0 | 4 | 1 | 0 | platform-core |
| `vyron-extension-sdk` | 1 340 | 0 | 7 | 4 | 0 | — |
| `vyron-extensions` | 7 715 | 5 644 | 152 | 21 | 1 | filesystem, net, platform-core, settings, update |
| `vyron-filesystem` | 12 571 | 3 972 | 178 | 32 | 3 | core, editor, platform-core |
| `vyron-forge` | 8 346 | 5 391 | 161 | 26 | 1 | git, net |
| `vyron-game-studio` | 2 726 | 0 | 19 | 2 | 0 | core, filesystem, panel |
| `vyron-git` | 25 349 | 11 969 | 383 | 34 | 3 | — |
| `vyron-highlight` | 3 463 | 308 | 37 | 5 | 0 | core, editor |
| `vyron-journal` | 1 088 | 293 | 19 | 5 | 1 | core, security |
| `vyron-lsp` | 3 862 | 1 519 | 29 | 6 | 4 | core, platform-core |
| `vyron-markdown` | 2 317 | 0 | 9 | 3 | 0 | core, filesystem, highlight, panel |
| `vyron-model-studio` | 4 763 | 946 | 41 | 4 | 0 | core, filesystem, panel, security |
| `vyron-net` | 802 | 0 | 12 | 2 | 1 | — |
| `vyron-nvim-view` | 1 914 | 0 | 6 | 1 | 0 | nvim |
| `vyron-nvim` | 3 004 | 512 | 17 | 4 | 2 | — |
| `vyron-panel` | 3 478 | 502 | 18 | 18 | 1 | container, core, filesystem, forge, git, highlight, settings |
| `vyron-panels` | 29 395 | 873 | 234 | 45 | 5 | agent, ai, container, core, dap, editor, editor-view, extensions, filesystem, git, highlight, journal, markdown, net, panel, security, settings, terminal, understand |
| `vyron-platform-core` | 1 182 | 571 | 20 | 8 | 0 | — |
| `vyron-sandbox` | 1 690 | 673 | 13 | 5 | 0 | — |
| `vyron-security-toolkit` | 6 912 | 1 423 | 73 | 13 | 0 | artifacts, core, git, net, panel, understand |
| `vyron-security` | 8 978 | 0 | 67 | 10 | 0 | core, filesystem, git, net |
| `vyron-server` | 6 039 | 3 366 | 52 | 17 | 0 | collaboration, net, platform-core |
| `vyron-settings` | 7 079 | 0 | 94 | 8 | 0 | core |
| `vyron-ssh` | 4 941 | 2 615 | 68 | 13 | 5 | core, filesystem, platform-core |
| `vyron-terminal` | 2 204 | 0 | 25 | 4 | 4 | — |
| `vyron-tools` | 55 275 | 6 207 | 436 | 80 | 2 | artifacts, collaboration, container, core, deps, editor-view, filesystem, forge, git, journal, markdown, panel, platform-core, security, settings, understand, workflow |
| `vyron-ui` | 95 925 | 55 264 | 1200 | 198 | 0 | agent, ai, container, core, dap, database-studio, db, deps, editor, editor-view, event-bus, extensions, filesystem, forge, game-studio, git, highlight, journal, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, platform-core, security, security-toolkit, settings, ssh, terminal, tools, understand, update |
| `vyron-understand` | 34 328 | 3 810 | 348 | 66 | 0 | core, deps, filesystem, git, highlight, net, platform-core, security |
| `vyron-update` | 2 147 | 1 441 | 31 | 6 | 2 (2 par `thread::spawn`) | net |
| `vyron-worker` | 768 | 308 | 3 | 4 | 0 | artifacts, collaboration, core, filesystem, platform-core, sandbox, security, workflow |
| `vyron-workflow` | 6 855 | 4 668 | 130 | 17 | 1 | artifacts, core, filesystem, git, platform-core, sandbox, security, understand |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 12 035 |
| `crates/vyron-git/src/online/take.rs` | 3 481 |
| `crates/vyron-database-studio/src/lib.rs` | 3 344 |
| `crates/vyron-understand/src/test_radar.rs` | 3 289 |
| `crates/vyron-agent/src/tools.rs` | 3 254 |
| `crates/vyron-ui/src/workbench.rs` | 3 001 |
| `crates/vyron-highlight/src/lib.rs` | 2 692 |
| `crates/vyron-db/src/lib.rs` | 2 667 |
| `crates/vyron-git/src/online/copy.rs` | 2 585 |
| `crates/vyron-lsp/src/proto.rs` | 2 525 |
| `crates/vyron-settings/src/settings.rs` | 2 509 |
| `crates/vyron-agent/src/aside.rs` | 2 489 |
