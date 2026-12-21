# Les chiffres de VYRON

Mesurés le 21/12/2026 sur le commit `98b46fc` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 511 |
| Crates | 30 |
| Lignes de Rust | 214 310, dont 192 373 de code et 21 937 de tests à part |
| `vyron-ui` | 45 566 lignes de code, 23 % du code |
| Fonctions de test | 1 216, dont 19 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 385 |
| `Workbench` | 154 champs ; `Workbench::run` fait 1 030 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 32 (9 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 21 |
| Fichiers qui configurent un client HTTP (B-02) | 11 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-agent` | 4 869 | 527 | 42 | 8 | 1 (1 par `thread::spawn`) | ai, core, filesystem, git, insight |
| `vyron-ai` | 2 286 | 0 | 24 | 5 | 0 | — |
| `vyron-app` | 504 | 15 | 5 | 5 | 0 | core, settings, ui |
| `vyron-core` | 14 301 | 112 | 63 | 17 | 0 | — |
| `vyron-dap` | 1 026 | 572 | 7 | 2 | 5 | core, lsp |
| `vyron-database-studio` | 2 471 | 0 | 2 | 2 | 2 | core, db, filesystem, git, panel |
| `vyron-db` | 3 659 | 437 | 24 | 4 | 0 | — |
| `vyron-deps` | 1 818 | 0 | 10 | 4 | 0 | — |
| `vyron-editor-view` | 12 811 | 154 | 85 | 29 | 0 | core, editor, filesystem, git, highlight, insight, lsp, markdown, panel, settings |
| `vyron-editor` | 7 341 | 0 | 83 | 6 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 031 | 1 082 | 31 | 8 | 1 (1 par `thread::spawn`) | update |
| `vyron-filesystem` | 3 804 | 0 | 45 | 13 | 2 | core |
| `vyron-game-studio` | 1 396 | 0 | 2 | 1 | 1 | core, filesystem, insight, panel |
| `vyron-git` | 3 688 | 0 | 32 | 9 | 0 | — |
| `vyron-highlight` | 4 951 | 0 | 13 | 2 | 0 | core, editor |
| `vyron-insight` | 32 847 | 0 | 209 | 54 | 12 (7 par `thread::spawn`) | core, deps, filesystem, git |
| `vyron-lsp` | 4 209 | 745 | 24 | 3 | 4 | core |
| `vyron-markdown` | 1 611 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 1 624 | 302 | 7 | 1 | 0 | core, insight, panel |
| `vyron-nvim-view` | 1 762 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 639 | 343 | 12 | 4 | 1 | — |
| `vyron-panel` | 1 898 | 0 | 13 | 14 | 1 | ai, core, filesystem, git, highlight, settings |
| `vyron-panels` | 5 963 | 0 | 16 | 13 | 1 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, insight, markdown, panel, settings, terminal |
| `vyron-security-toolkit` | 2 100 | 451 | 13 | 1 | 0 | core, insight, panel |
| `vyron-settings` | 2 585 | 0 | 27 | 5 | 0 | core |
| `vyron-terminal` | 1 150 | 0 | 10 | 4 | 1 | — |
| `vyron-tools` | 20 175 | 0 | 26 | 29 | 0 | core, deps, filesystem, git, insight, panel |
| `vyron-ui` | 45 566 | 16 575 | 365 | 87 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, game-studio, git, highlight, insight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security-toolkit, settings, terminal, tools, update |
| `vyron-update` | 828 | 622 | 15 | 3 | 0 | — |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-ui/src/view.rs` | 7 630 |
| `crates/vyron-core/src/i18n.rs` | 6 287 |
| `crates/vyron-editor/src/buffer.rs` | 5 467 |
| `crates/vyron-highlight/src/lib.rs` | 4 775 |
| `crates/vyron-ui/src/lsp.rs` | 4 227 |
| `crates/vyron-editor-view/src/editor.rs` | 3 756 |
| `crates/vyron-ui/src/workbench.rs` | 3 670 |
| `crates/vyron-lsp/src/proto.rs` | 2 372 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 100 |
| `crates/vyron-db/src/lib.rs` | 2 051 |
| `crates/vyron-core/src/command.rs` | 1 893 |
| `crates/vyron-agent/src/tools.rs` | 1 877 |
