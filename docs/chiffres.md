# Les chiffres de VYRON

Mesurés le 24/12/2026 sur le commit `39d6e0d` de la branche `logiciel`, par `scripts/chiffres.sh`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : `scripts/chiffres.sh > docs/chiffres.md`.

Les lignes sont comptées comme `wc -l` les compte (lignes vides et commentaires compris). Le **code** est tout fichier `.rs` d'une crate hors de son dossier `tests/` et de ses fichiers `tests.rs` ; les tests écrits dans un module (`mod tests`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | 635 |
| Crates | 34 |
| Lignes de Rust | 355 442, dont 288 693 de code et 66 749 de tests à part |
| `vyron-ui` | 73 542 lignes de code, 25 % du code |
| Fonctions de test | 2 822, dont 39 marquées `#[ignore]` (vrais serveurs, lancées par la CI) |
| Commandes | 392 |
| `Workbench` | 34 champs ; `Workbench::run` fait 31 lignes |
| Fils lancés à la main dans le code du programme (B-01) | 35 (3 par `thread::spawn`) |
| Canaux `mpsc` hors tests | 36 |
| Fichiers qui configurent un client HTTP (B-02) | 1 |

## Crate par crate

Les crates de VYRON dont chacune dépend (`[dependencies]`, sans le préfixe `vyron-`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
| `vyron-acp` | 2 173 | 1 186 | 35 | 4 | 1 | core |
| `vyron-agent` | 12 554 | 4 680 | 155 | 18 | 1 | acp, ai, core, filesystem, git, security, understand |
| `vyron-ai` | 2 463 | 0 | 27 | 6 | 0 | net |
| `vyron-app` | 923 | 442 | 16 | 8 | 1 (1 par `thread::spawn`) | core, settings, ui, update |
| `vyron-core` | 19 597 | 2 284 | 152 | 30 | 0 | — |
| `vyron-dap` | 2 015 | 1 252 | 36 | 4 | 5 | core |
| `vyron-database-studio` | 3 831 | 0 | 33 | 2 | 0 | core, db, filesystem, panel |
| `vyron-db` | 4 201 | 440 | 32 | 4 | 0 | — |
| `vyron-deps` | 1 841 | 0 | 11 | 4 | 0 | net |
| `vyron-editor-view` | 16 068 | 154 | 102 | 47 | 1 | core, editor, filesystem, git, highlight, lsp, markdown, panel, settings, understand |
| `vyron-editor` | 7 476 | 0 | 83 | 18 | 0 | — |
| `vyron-extension-sdk` | 460 | 0 | 3 | 2 | 0 | — |
| `vyron-extensions` | 2 224 | 1 129 | 32 | 9 | 1 | net, update |
| `vyron-filesystem` | 6 794 | 913 | 87 | 16 | 2 | core |
| `vyron-forge` | 4 339 | 2 878 | 102 | 13 | 0 | net |
| `vyron-game-studio` | 2 624 | 0 | 17 | 2 | 0 | core, filesystem, panel, understand |
| `vyron-git` | 20 212 | 10 194 | 313 | 23 | 3 | — |
| `vyron-highlight` | 2 645 | 114 | 20 | 4 | 0 | core, editor |
| `vyron-lsp` | 3 488 | 914 | 28 | 5 | 4 | core |
| `vyron-markdown` | 1 619 | 0 | 4 | 2 | 0 | core, highlight, panel |
| `vyron-model-studio` | 4 738 | 915 | 40 | 4 | 0 | core, panel, security |
| `vyron-net` | 252 | 0 | 4 | 1 | 0 | — |
| `vyron-nvim-view` | 1 767 | 0 | 4 | 1 | 0 | nvim |
| `vyron-nvim` | 2 846 | 451 | 14 | 4 | 1 | — |
| `vyron-panel` | 2 528 | 374 | 16 | 17 | 1 | core, filesystem, git, highlight, settings |
| `vyron-panels` | 19 261 | 0 | 138 | 28 | 5 | agent, ai, core, dap, editor, editor-view, extensions, filesystem, git, highlight, markdown, net, panel, security, settings, terminal, understand |
| `vyron-security-toolkit` | 6 261 | 1 198 | 62 | 11 | 0 | core, net, panel |
| `vyron-security` | 8 682 | 0 | 60 | 10 | 0 | core, filesystem, git, net |
| `vyron-settings` | 4 037 | 0 | 51 | 5 | 0 | core |
| `vyron-terminal` | 1 225 | 0 | 11 | 4 | 1 | — |
| `vyron-tools` | 29 248 | 392 | 174 | 36 | 2 | core, deps, editor-view, filesystem, git, panel, security, understand |
| `vyron-ui` | 73 542 | 35 433 | 811 | 158 | 0 | agent, ai, core, dap, database-studio, db, deps, editor, editor-view, extensions, filesystem, forge, game-studio, git, highlight, lsp, markdown, model-studio, nvim, nvim-view, panel, panels, security, security-toolkit, settings, terminal, tools, understand, update |
| `vyron-understand` | 14 612 | 0 | 118 | 24 | 4 | core, deps, filesystem, git, net, security |
| `vyron-update` | 2 147 | 1 406 | 31 | 6 | 2 (2 par `thread::spawn`) | net |

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
| `crates/vyron-core/src/i18n.rs` | 8 076 |
| `crates/vyron-git/src/online/take.rs` | 3 314 |
| `crates/vyron-database-studio/src/lib.rs` | 3 098 |
| `crates/vyron-db/src/lib.rs` | 2 592 |
| `crates/vyron-ui/src/workbench.rs` | 2 581 |
| `crates/vyron-git/src/online/copy.rs` | 2 487 |
| `crates/vyron-panels/src/external.rs` | 2 443 |
| `crates/vyron-lsp/src/proto.rs` | 2 426 |
| `crates/vyron-agent/src/tools.rs` | 2 387 |
| `crates/vyron-highlight/src/lib.rs` | 2 235 |
| `crates/vyron-agent/src/aside.rs` | 2 231 |
| `crates/vyron-security-toolkit/src/lib.rs` | 2 167 |
