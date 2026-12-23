# Les chiffres de VYRON

Mesurés le 23/12/2026 sur le commit `944b23a` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 616 |
| Crates | 34 |
| Lignes de Rust | 327 172, dont 271 370 de code et 55 802 de tests à part |
| `vyron-ui` | 65 689 lignes de code, 24 % du code |
| Fonctions de test | 2 458, dont 39 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 390 |
| `Workbench` | 34 champs ; `Workbench::run` fait 31 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 35 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 36 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 173 | 1 186 | 35 | 4 | 1 | core |
| `vyron-agent` | 12 168 | 4 651 | 149 | 17 | 1 | acp, ai, core, filesystem, git, security, understand |
| `vyron-ai` | 2 463 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 923 | 442 | 16 | 8 | 1 (1 par `thread::spawn`) | core, settings, ui, update |
| `vyron-core` | 19 130 | 2 073 | 143 | 30 | 0 | — |
| `vyron-dap` | 2 007 | 1 222 | 36 | 4 | 5 | core |
| `vyron-database-studio` | 3 783 | 0 | 32 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 1 841 | 0 | 11 | 4 | 0 | net |
| `vyron-editor-view` | 15 968 | 154 | 98 | 47 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 476 | 0 | 83 | 18 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 224 | 1 123 | 32 | 9 | 1 | net, update |
| `vyron-filesystem` | 6 157 | 913 | 76 | 15 | 2 | core |
| `vyron-forge` | 2 298 | 1 235 | 50 | 10 | 0 | net |
| `vyron-game-studio` | 2 563 | 0 | 16 | 2 | 0 | core, filesystem, panel, understand |
| `vyron-git` | 16 324 | 7 656 | 233 | 21 | 3 | — |
| `vyron-highlight` | 2 645 | 114 | 20 | 4 | 0 | core, editor |
| `vyron-lsp` | 3 488 | 914 | 28 | 5 | 4 | core |
| `vyron-markdown` | 1 611 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 4 719 | 896 | 39 | 4 | 0 | core, panel, security |
| `vyron-net` | 252 | 0 | 4 | 1 | 0 | — |
| `vyron-nvim-view` | 1 762 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 715 | 358 | 12 | 4 | 1 | — |
| `vyron-panel` | 2 187 | 367 | 15 | 16 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 18 994 | 0 | 135 | 28 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-security-toolkit` | 6 261 | 1 198 | 62 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 677 | 0 | 60 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 3 939 | 0 | 49 | 5 | 0 | core |
| `vyron-terminal` | 1 237 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 28 751 | 391 | 163 | 35 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 65 689 | 29 063 | 640 | 151 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, forge, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 14 137 | 0 | 109 | 24 | 4 | core, deps, filesystem, git, net, security |
| `vyron-update` | 2 147 | 1 406 | 31 | 6 | 2 (2 par `thread::spawn`) | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 7 818 |
| `crates/vyron-git/src/online/take.rs` | 3 151 |
| `crates/vyron-database-studio/src/lib.rs` | 3 050 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-ui/src/workbench.rs` | 2 539 |
| `crates/vyron-panels/src/external.rs` | 2 426 |
| `crates/vyron-lsp/src/proto.rs` | 2 426 |
| `crates/vyron-agent/src/tools.rs` | 2 272 |
| `crates/vyron-highlight/src/lib.rs` | 2 235 |
| `crates/vyron-git/src/online/copy.rs` | 2 196 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 167 |
| `crates/vyron-agent/src/aside.rs` | 2 167 |
