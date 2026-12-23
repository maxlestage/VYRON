# Les chiffres de VYRON

Mesurés le 23/12/2026 sur le commit `12ea289` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 588 |
| Crates | 33 |
| Lignes de Rust | 238 919, dont 212 063 de code et 26 856 de tests à part |
| `vyron-ui` | 49 792 lignes de code, 23 % du code |
| Fonctions de test | 1 561, dont 20 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 387 |
| `Workbench` | 32 champs ; `Workbench::run` fait 30 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 29 |
| Canaux `mpsc` hors tests | 25 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 073 | 1 114 | 32 | 4 | 1 | core |
| `vyron-agent` | 5 414 | 572 | 49 | 8 | 1 | ai, core, filesystem, git, security, understand |
| `vyron-ai` | 2 328 | 0 | 25 | 5 | 0 | net |
| `vyron-app` | 504 | 15 | 5 | 5 | 0 | core, settings, ui |
| `vyron-core` | 15 827 | 361 | 84 | 24 | 0 | — |
| `vyron-dap` | 1 084 | 614 | 9 | 2 | 5 | core |
| `vyron-database-studio` | 3 516 | 0 | 26 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 157 | 440 | 31 | 4 | 0 | — |
| `vyron-deps` | 1 841 | 0 | 11 | 4 | 0 | net |
| `vyron-editor-view` | 15 931 | 154 | 98 | 47 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 476 | 0 | 83 | 18 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 026 | 1 082 | 31 | 8 | 1 | net, update |
| `vyron-filesystem` | 3 873 | 0 | 46 | 13 | 2 | core |
| `vyron-game-studio` | 2 544 | 0 | 15 | 2 | 0 | core, filesystem, panel, understand |
| `vyron-git` | 4 504 | 0 | 40 | 10 | 0 | — |
| `vyron-highlight` | 2 645 | 114 | 20 | 4 | 0 | core, editor |
| `vyron-lsp` | 3 483 | 870 | 28 | 5 | 4 | core |
| `vyron-markdown` | 1 611 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 4 667 | 830 | 38 | 4 | 0 | core, panel, security |
| `vyron-net` | 252 | 0 | 4 | 1 | 0 | — |
| `vyron-nvim-view` | 1 762 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 639 | 343 | 12 | 4 | 1 | — |
| `vyron-panel` | 2 056 | 311 | 15 | 15 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 11 130 | 0 | 63 | 19 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-security-toolkit` | 6 261 | 1 198 | 62 | 11 | 0 | core, net, panel |
| `vyron-security` | 6 888 | 0 | 43 | 9 | 0 | core, filesystem, git, net |
| `vyron-settings` | 2 589 | 0 | 27 | 5 | 0 | core |
| `vyron-terminal` | 1 224 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 27 560 | 0 | 137 | 34 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 49 792 | 18 200 | 393 | 134 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 13 131 | 0 | 96 | 22 | 4 | core, deps, filesystem, git, net, security |
| `vyron-update` | 815 | 638 | 16 | 3 | 0 | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 6 508 |
| `crates/vyron-database-studio/src/lib.rs` | 2 790 |
| `crates/vyron-db/src/lib.rs` | 2 549 |
| `crates/vyron-lsp/src/proto.rs` | 2 425 |
| `crates/vyron-ui/src/workbench.rs` | 2 339 |
| `crates/vyron-highlight/src/lib.rs` | 2 235 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 167 |
| `crates/vyron-agent/src/tools.rs` | 2 057 |
| `crates/vyron-core/src/command.rs` | 1 903 |
| `crates/vyron-ui/src/terminal.rs` | 1 784 |
| `crates/vyron-nvim-view/src/lib.rs` | 1 762 |
| `crates/vyron-model-studio/src/models.rs` | 1 740 |
