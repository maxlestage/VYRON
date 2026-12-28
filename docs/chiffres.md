# Les chiffres de VYRON

Mesurés le 28/12/2026 sur le commit `e814191` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 781 |
| Crates | 40 |
| Lignes de Rust | 489 361, dont 381 169 de code et 108 192 de tests à part |
| `vyron-ui` | 89 337 lignes de code, 23 % du code |
| Fonctions de test | 4 201, dont 112 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 406 |
| `Workbench` | 37 champs ; `Workbench::run` fait 33 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 44 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 49 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 173 | 1 186 | 35 | 4 | 1 | core |
| `vyron-agent` | 20 693 | 8 638 | 294 | 37 | 0 | acp, ai, core, filesystem, git, platform-core, sandbox, security, understand |
| `vyron-ai` | 2 460 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 1 088 | 442 | 18 | 8 | 1 (1 par `thread::spawn`) | core, sandbox, settings, ssh, ui, update |
| `vyron-core` | 25 040 | 6 346 | 251 | 42 | 2 | platform-core |
| `vyron-dap` | 7 177 | 2 914 | 117 | 15 | 6 | core |
| `vyron-database-studio` | 3 942 | 0 | 35 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 2 164 | 0 | 15 | 4 | 0 | net |
| `vyron-editor-view` | 18 284 | 154 | 135 | 50 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 654 | 0 | 85 | 19 | 0 | — |
| `vyron-event-bus` | 265 | 0 | 4 | 1 | 0 | platform-core |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 562 | 1 747 | 44 | 10 | 1 | net, update |
| `vyron-filesystem` | 12 001 | 3 904 | 171 | 31 | 3 | core, editor, platform-core |
| `vyron-forge` | 5 076 | 3 944 | 122 | 14 | 1 | git, net |
| `vyron-game-studio` | 2 724 | 0 | 19 | 2 | 0 | core, filesystem, panel |
| `vyron-git` | 24 003 | 11 809 | 365 | 28 | 3 | — |
| `vyron-highlight` | 3 036 | 308 | 31 | 5 | 0 | core, editor |
| `vyron-journal` | 1 082 | 285 | 19 | 5 | 1 | core, security |
| `vyron-lsp` | 3 625 | 1 264 | 29 | 5 | 3 | core |
| `vyron-markdown` | 1 625 | 0 | 4 | 2 | 0 | core, filesystem, highlight, panel |
| `vyron-model-studio` | 4 763 | 946 | 41 | 4 | 0 | core, filesystem, panel, security |
| `vyron-net` | 289 | 0 | 5 | 1 | 0 | — |
| `vyron-nvim-view` | 1 767 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 865 | 512 | 15 | 4 | 1 | — |
| `vyron-panel` | 3 045 | 497 | 17 | 17 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 24 225 | 752 | 196 | 37 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, journal, markdown, net, panel, security, settings, terminal, understand |
| `vyron-platform-core` | 930 | 519 | 17 | 6 | 0 | — |
| `vyron-sandbox` | 1 690 | 673 | 13 | 5 | 0 | — |
| `vyron-security-toolkit` | 6 279 | 1 218 | 63 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 978 | 0 | 67 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 6 129 | 0 | 83 | 6 | 0 | core |
| `vyron-ssh` | 4 941 | 2 615 | 68 | 13 | 5 | core, filesystem, platform-core |
| `vyron-terminal` | 1 998 | 0 | 23 | 4 | 4 | — |
| `vyron-tools` | 40 026 | 1 817 | 290 | 53 | 2 | core, deps, editor-view, filesystem, git, journal, markdown, panel, security, settings, understand, workflow |
| `vyron-ui` | 89 337 | 49 720 | 1103 | 183 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, event-bus, extensions, filesystem, forge, game-studio, git, highlight, journal, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, platform-core, security, security-toolkit, settings, ssh, terminal, tools, understand, update |
| `vyron-understand` | 26 864 | 2 027 | 251 | 47 | 0 | core, deps, filesystem, git, highlight, net, platform-core, security |
| `vyron-update` | 2 147 | 1 406 | 31 | 6 | 2 (2 par `thread::spawn`) | net |
| `vyron-workflow` | 3 561 | 2 109 | 59 | 10 | 1 | core, filesystem, platform-core, sandbox, security |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 9 807 |
| `crates/vyron-git/src/online/take.rs` | 3 481 |
| `crates/vyron-understand/src/test_radar.rs` | 3 257 |
| `crates/vyron-database-studio/src/lib.rs` | 3 209 |
| `crates/vyron-agent/src/tools.rs` | 3 094 |
| `crates/vyron-ui/src/workbench.rs` | 2 896 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-git/src/online/copy.rs` | 2 585 |
| `crates/vyron-lsp/src/proto.rs` | 2 498 |
| `crates/vyron-agent/src/aside.rs` | 2 489 |
| `crates/vyron-panels/src/external.rs` | 2 406 |
| `crates/vyron-settings/src/state.rs` | 2 321 |
