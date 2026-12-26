# Les chiffres de VYRON

Mesurés le 26/12/2026 sur le commit `4f180fb` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 683 |
| Crates | 36 |
| Lignes de Rust | 405 252, dont 319 476 de code et 85 776 de tests à part |
| `vyron-ui` | 79 509 lignes de code, 24 % du code |
| Fonctions de test | 3 500, dont 60 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 392 |
| `Workbench` | 36 champs ; `Workbench::run` fait 32 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 32 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 39 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 173 | 1 186 | 35 | 4 | 1 | core |
| `vyron-agent` | 14 623 | 5 955 | 199 | 21 | 0 | acp, ai, core, filesystem, git, platform-core, security, understand |
| `vyron-ai` | 2 461 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 1 057 | 442 | 18 | 8 | 1 (1 par `thread::spawn`) | core, settings, ui, update |
| `vyron-core` | 22 867 | 4 853 | 225 | 41 | 2 | platform-core |
| `vyron-dap` | 3 555 | 1 936 | 68 | 7 | 5 | core |
| `vyron-database-studio` | 3 939 | 0 | 35 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 2 164 | 0 | 15 | 4 | 0 | net |
| `vyron-editor-view` | 17 592 | 154 | 130 | 48 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 654 | 0 | 85 | 19 | 0 | — |
| `vyron-event-bus` | 253 | 0 | 4 | 1 | 0 | platform-core |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 562 | 1 747 | 44 | 10 | 1 | net, update |
| `vyron-filesystem` | 9 928 | 2 824 | 147 | 24 | 2 | core, editor, platform-core |
| `vyron-forge` | 5 076 | 3 944 | 122 | 14 | 1 | git, net |
| `vyron-game-studio` | 2 723 | 0 | 19 | 2 | 0 | core, filesystem, panel |
| `vyron-git` | 23 346 | 11 509 | 359 | 27 | 3 | — |
| `vyron-highlight` | 3 036 | 308 | 31 | 5 | 0 | core, editor |
| `vyron-lsp` | 3 589 | 1 224 | 29 | 5 | 3 | core |
| `vyron-markdown` | 1 625 | 0 | 4 | 2 | 0 | core, filesystem, highlight, panel |
| `vyron-model-studio` | 4 763 | 946 | 41 | 4 | 0 | core, filesystem, panel, security |
| `vyron-net` | 289 | 0 | 5 | 1 | 0 | — |
| `vyron-nvim-view` | 1 767 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 859 | 492 | 15 | 4 | 1 | — |
| `vyron-panel` | 2 749 | 469 | 17 | 17 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 19 734 | 0 | 148 | 28 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-platform-core` | 714 | 362 | 13 | 6 | 0 | — |
| `vyron-security-toolkit` | 6 279 | 1 218 | 63 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 961 | 0 | 67 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 5 410 | 0 | 76 | 5 | 0 | core |
| `vyron-terminal` | 1 225 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 31 648 | 434 | 223 | 38 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 79 509 | 43 927 | 1010 | 165 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, event-bus, extensions, filesystem, forge, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, platform-core, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 16 538 | 0 | 145 | 26 | 0 | core, deps, filesystem, git, net, platform-core, security |
| `vyron-update` | 2 147 | 1 406 | 31 | 6 | 2 (2 par `thread::spawn`) | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 8 261 |
| `crates/vyron-git/src/online/take.rs` | 3 481 |
| `crates/vyron-database-studio/src/lib.rs` | 3 206 |
| `crates/vyron-ui/src/workbench.rs` | 2 745 |
| `crates/vyron-understand/src/test_radar.rs` | 2 736 |
| `crates/vyron-agent/src/tools.rs` | 2 593 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-git/src/online/copy.rs` | 2 585 |
| `crates/vyron-lsp/src/proto.rs` | 2 498 |
| `crates/vyron-panels/src/external.rs` | 2 444 |
| `crates/vyron-highlight/src/lib.rs` | 2 273 |
| `crates/vyron-agent/src/aside.rs` | 2 232 |
