# Les chiffres de VYRON

Mesurés le 22/12/2026 sur le commit `233ddc7` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 555 |
| Crates | 33 |
| Lignes de Rust | 218 238, dont 195 987 de code et 22 251 de tests à part |
| `vyron-ui` | 47 127 lignes de code, 24 % du code |
| Fonctions de test | 1 237, dont 19 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 385 |
| `Workbench` | 32 champs ; `Workbench::run` fait 30 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 28 |
| Canaux `mpsc` hors tests | 22 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-agent` | 4 882 | 527 | 42 | 8 | 1 | ai, core, filesystem, git, security, understand |
| `vyron-ai` | 2 279 | 0 | 24 | 5 | 0 | net |
| `vyron-app` | 504 | 15 | 5 | 5 | 0 | core, settings, ui |
| `vyron-core` | 14 722 | 112 | 70 | 21 | 0 | — |
| `vyron-dap` | 1 026 | 572 | 7 | 2 | 5 | core, lsp |
| `vyron-database-studio` | 2 523 | 0 | 4 | 2 | 0 | core, db, filesystem, git, panel |
| `vyron-db` | 3 659 | 437 | 24 | 4 | 0 | — |
| `vyron-deps` | 1 805 | 0 | 10 | 4 | 0 | net |
| `vyron-editor-view` | 14 005 | 154 | 85 | 45 | 0 | core, editor, filesystem, git, highlight, insight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 341 | 0 | 83 | 6 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 026 | 1 082 | 31 | 8 | 1 | net, update |
| `vyron-filesystem` | 3 804 | 0 | 45 | 13 | 2 | core |
| `vyron-game-studio` | 2 230 | 0 | 7 | 2 | 0 | core, filesystem, panel, understand |
| `vyron-git` | 3 688 | 0 | 32 | 9 | 0 | — |
| `vyron-highlight` | 4 951 | 0 | 13 | 2 | 0 | core, editor |
| `vyron-insight` | 8 536 | 0 | 56 | 13 | 8 | core, filesystem, git, net, security, understand |
| `vyron-lsp` | 4 314 | 761 | 25 | 3 | 4 | core |
| `vyron-markdown` | 1 611 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 4 401 | 302 | 20 | 4 | 0 | core, insight, panel, security |
| `vyron-net` | 252 | 0 | 4 | 1 | 0 | — |
| `vyron-nvim-view` | 1 762 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 639 | 343 | 12 | 4 | 1 | — |
| `vyron-panel` | 1 993 | 0 | 15 | 15 | 1 | ai, core, filesystem, git, highlight, settings |
| `vyron-panels` | 6 025 | 0 | 17 | 13 | 0 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, insight, markdown, panel, settings, terminal, understand |
| `vyron-security-toolkit` | 6 076 | 448 | 41 | 11 | 0 | core, net, panel |
| `vyron-security` | 6 459 | 0 | 40 | 9 | 0 | core, filesystem, git, net |
| `vyron-settings` | 2 585 | 0 | 27 | 5 | 0 | core |
| `vyron-terminal` | 1 150 | 0 | 10 | 4 | 1 | — |
| `vyron-tools` | 20 180 | 0 | 26 | 29 | 0 | core, deps, filesystem, git, insight, panel, security, understand |
| `vyron-ui` | 47 127 | 16 876 | 371 | 106 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, game-studio, git, highlight, insight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 10 157 | 0 | 65 | 19 | 4 | core, deps, filesystem, git, net, security |
| `vyron-update` | 815 | 622 | 15 | 3 | 0 | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-ui/src/view.rs` | 7 641 |
| `crates/vyron-core/src/i18n.rs` | 6 326 |
| `crates/vyron-editor/src/buffer.rs` | 5 467 |
| `crates/vyron-highlight/src/lib.rs` | 4 775 |
| `crates/vyron-ui/src/lsp.rs` | 4 391 |
| `crates/vyron-lsp/src/proto.rs` | 2 372 |
| `crates/vyron-ui/src/workbench.rs` | 2 328 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 100 |
| `crates/vyron-db/src/lib.rs` | 2 051 |
| `crates/vyron-database-studio/src/lib.rs` | 1 927 |
| `crates/vyron-core/src/command.rs` | 1 893 |
| `crates/vyron-agent/src/tools.rs` | 1 890 |
