# Les chiffres de VYRON

Mesurés le 23/12/2026 sur le commit `fbeedce` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 592 |
| Crates | 34 |
| Lignes de Rust | 260 129, dont 227 703 de code et 32 426 de tests à part |
| `vyron-ui` | 53 802 lignes de code, 23 % du code |
| Fonctions de test | 1 729, dont 21 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 389 |
| `Workbench` | 33 champs ; `Workbench::run` fait 31 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 31 |
| Canaux `mpsc` hors tests | 26 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 100 | 1 114 | 33 | 4 | 1 | core |
| `vyron-agent` | 9 218 | 2 135 | 84 | 10 | 1 | acp, ai, core, filesystem, git, security, understand |
| `vyron-ai` | 2 328 | 0 | 25 | 5 | 0 | net |
| `vyron-app` | 504 | 15 | 5 | 5 | 0 | core, settings, ui |
| `vyron-core` | 16 203 | 366 | 84 | 24 | 0 | — |
| `vyron-dap` | 1 084 | 614 | 9 | 2 | 5 | core |
| `vyron-database-studio` | 3 516 | 0 | 26 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 157 | 440 | 31 | 4 | 0 | — |
| `vyron-deps` | 1 841 | 0 | 11 | 4 | 0 | net |
| `vyron-editor-view` | 15 931 | 154 | 98 | 47 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 476 | 0 | 83 | 18 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 026 | 1 082 | 31 | 8 | 1 | net, update |
| `vyron-filesystem` | 3 873 | 0 | 46 | 13 | 2 | core |
| `vyron-forge` | 2 030 | 1 015 | 38 | 10 | 0 | net |
| `vyron-game-studio` | 2 544 | 0 | 15 | 2 | 0 | core, filesystem, panel, understand |
| `vyron-git` | 9 636 | 1 827 | 102 | 15 | 2 | — |
| `vyron-highlight` | 2 645 | 114 | 20 | 4 | 0 | core, editor |
| `vyron-lsp` | 3 483 | 870 | 28 | 5 | 4 | core |
| `vyron-markdown` | 1 611 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 4 667 | 830 | 38 | 4 | 0 | core, panel, security |
| `vyron-net` | 252 | 0 | 4 | 1 | 0 | — |
| `vyron-nvim-view` | 1 762 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 694 | 343 | 12 | 4 | 1 | — |
| `vyron-panel` | 2 066 | 311 | 15 | 15 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 11 130 | 0 | 63 | 19 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-security-toolkit` | 6 261 | 1 198 | 62 | 11 | 0 | core, net, panel |
| `vyron-security` | 6 888 | 0 | 43 | 9 | 0 | core, filesystem, git, net |
| `vyron-settings` | 2 745 | 0 | 29 | 5 | 0 | core |
| `vyron-terminal` | 1 224 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 27 600 | 0 | 139 | 34 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 53 802 | 19 360 | 421 | 139 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 13 131 | 0 | 96 | 22 | 4 | core, deps, filesystem, git, net, security |
| `vyron-update` | 815 | 638 | 16 | 3 | 0 | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 6 876 |
| `crates/vyron-database-studio/src/lib.rs` | 2 790 |
| `crates/vyron-db/src/lib.rs` | 2 549 |
| `crates/vyron-lsp/src/proto.rs` | 2 425 |
| `crates/vyron-ui/src/workbench.rs` | 2 377 |
| `crates/vyron-highlight/src/lib.rs` | 2 235 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 167 |
| `crates/vyron-agent/src/tools.rs` | 2 125 |
| `crates/vyron-agent/src/aside.rs` | 2 084 |
| `crates/vyron-core/src/command.rs` | 1 911 |
| `crates/vyron-git/src/lib.rs` | 1 802 |
| `crates/vyron-ui/src/terminal.rs` | 1 784 |
