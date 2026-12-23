# Les chiffres de VYRON

Mesurés le 23/12/2026 sur le commit `4ddabe2` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 606 |
| Crates | 34 |
| Lignes de Rust | 291 396, dont 249 046 de code et 42 350 de tests à part |
| `vyron-ui` | 62 432 lignes de code, 25 % du code |
| Fonctions de test | 2 070, dont 38 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 389 |
| `Workbench` | 33 champs ; `Workbench::run` fait 31 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 31 |
| Canaux `mpsc` hors tests | 29 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 096 | 1 114 | 33 | 4 | 1 | core |
| `vyron-agent` | 10 433 | 2 848 | 112 | 12 | 1 | acp, ai, core, filesystem, git, security, understand |
| `vyron-ai` | 2 463 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 683 | 171 | 11 | 7 | 0 | core, settings, ui |
| `vyron-core` | 17 097 | 1 759 | 107 | 26 | 0 | — |
| `vyron-dap` | 1 988 | 1 222 | 36 | 4 | 5 | core |
| `vyron-database-studio` | 3 783 | 0 | 32 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 1 841 | 0 | 11 | 4 | 0 | net |
| `vyron-editor-view` | 15 968 | 154 | 98 | 47 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 476 | 0 | 83 | 18 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 026 | 1 082 | 31 | 8 | 1 | net, update |
| `vyron-filesystem` | 3 894 | 0 | 46 | 13 | 2 | core |
| `vyron-forge` | 2 298 | 1 235 | 50 | 10 | 0 | net |
| `vyron-game-studio` | 2 563 | 0 | 16 | 2 | 0 | core, filesystem, panel, understand |
| `vyron-git` | 9 704 | 1 906 | 103 | 15 | 2 | — |
| `vyron-highlight` | 2 645 | 114 | 20 | 4 | 0 | core, editor |
| `vyron-lsp` | 3 487 | 914 | 28 | 5 | 4 | core |
| `vyron-markdown` | 1 611 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 4 719 | 896 | 39 | 4 | 0 | core, panel, security |
| `vyron-net` | 252 | 0 | 4 | 1 | 0 | — |
| `vyron-nvim-view` | 1 762 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 715 | 358 | 12 | 4 | 1 | — |
| `vyron-panel` | 2 145 | 360 | 15 | 15 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 16 266 | 0 | 109 | 25 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-security-toolkit` | 6 261 | 1 198 | 62 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 630 | 0 | 59 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 3 329 | 0 | 37 | 5 | 0 | core |
| `vyron-terminal` | 1 237 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 27 924 | 0 | 150 | 34 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 62 432 | 25 642 | 559 | 148 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, forge, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 13 715 | 0 | 101 | 23 | 4 | core, deps, filesystem, git, net, security |
| `vyron-update` | 942 | 937 | 25 | 3 | 0 | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 7 456 |
| `crates/vyron-database-studio/src/lib.rs` | 3 050 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-lsp/src/proto.rs` | 2 426 |
| `crates/vyron-ui/src/workbench.rs` | 2 422 |
| `crates/vyron-agent/src/tools.rs` | 2 352 |
| `crates/vyron-panels/src/external.rs` | 2 296 |
| `crates/vyron-highlight/src/lib.rs` | 2 235 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 167 |
| `crates/vyron-agent/src/aside.rs` | 2 087 |
| `crates/vyron-core/src/command.rs` | 1 911 |
| `crates/vyron-ui/src/terminal.rs` | 1 880 |
