# VYRON — Code without limits.

[English](README.md) · **Français** · [Español](README.es.md)

**VYRON**, l'IDE professionnel de nouvelle génération écrit exclusivement en Rust (`crates/`), et son site de présentation (`site/`).
Le site est écrit **uniquement en [Rythme](https://github.com/maxlestage/Rythme)**, avec le framework web **[Facile](https://github.com/maxlestage/Facile)**.

**En ligne :** https://maxlestage.github.io/VYRON/

## Ce qu'il contient

- **16 pages par langue** : l'accueil, 13 pages (fonctionnalités, langages, outils, IA, extensions, exclusivités, architecture, performances, sécurité, téléchargement, feuille de route, FAQ, à propos), les mentions légales et la confidentialité. Chaque page a sa couleur, un en-tête animé, et des liens vers les pages précédente et suivante.
- **3 langues** : français (`/`), anglais (`/en/`) et espagnol (`/es/`), avec `hreflang`, un sitemap et une page 404 traduite.
- **Mobile first**, sans aucun défilement horizontal, quelle que soit la largeur (vérifié de 320 px au bureau).
- **Beaucoup d'animations**, en CSS seul : transitions entre les pages (View Transitions), où l'icône d'une carte s'envole vers l'en-tête de sa page ; aurore, étoiles, lettres en 3D, frappe, compteurs, apparitions au défilement, jauges, orbites et bandeau défilant. Toutes s'arrêtent avec `prefers-reduced-motion`.
- **4 îlots vivants écrits en Rythme**, compilés en WebAssembly par Facile :
  - un éditeur qui tape du Rust, du RYTHME et du Python, avec suggestions IA et compilation ;
  - une palette de commandes ;
  - un assistant IA qui propose un diff ;
  - un sélecteur de thèmes.
- **PWA** : un manifeste, un service worker, un mode hors ligne et des icônes installables.
- **Un footer complet** : produit, fonctionnalités, développeurs, écosystème, plateformes, pages légales et choix de la langue.

## Le logiciel (phase 1 — Fondations)

VYRON lui-même est dans `crates/`, en Rust (édition 2024, Rust 1.100), avec une interface dessinée par **egui**.

```
crates/
  vyron-core        commandes, raccourcis, langages, journal, textes fr / en / es
  vyron-editor      le moteur de texte de VYRON : une corde équilibrée, sélections, historique
  vyron-settings    réglages TOML (utilisateur, puis projet), thèmes, dossiers récents
  vyron-filesystem  arborescence, UTF-8 / UTF-16, LF / CRLF, enregistrements atomiques, fil des fichiers
  vyron-nvim        un vrai Neovim dans VYRON (msgpack-RPC, ext_linegrid), compatible Neovide
  vyron-ui          la fenêtre : menus, explorateur, onglets, éditeur, panneaux, palette, préférences
  vyron-app         le programme `vyron`
themes/             VYRON Dark, VYRON Light, VYRON Aurora
```

Ce qui fonctionne aujourd'hui : ouvrir un dossier ou des fichiers (aussi par glisser-déposer), parcourir le projet, éditer avec annuler et rétablir, enregistrer sans jamais laisser de fichier à moitié écrit, garder l'encodage et les fins de ligne de chaque fichier, la palette de commandes (`Ctrl+Maj+P`), les préférences, trois thèmes, trois langues, des panneaux qu'on redimensionne et qu'on masque, une confirmation avant de perdre des modifications. Les emplacements des phases suivantes (terminal, Git, débogueur, IA…) sont déjà dans la fenêtre, chacun indiquant la phase qui l'apporte.

### L'éditeur

Le code est coloré pour 23 langages (Rust, Python, JavaScript / TypeScript, C / C++ / C#, Java, Kotlin, Swift, Dart, Go, PHP, Ruby, HTML, CSS, SQL, TOML, JSON, YAML, Markdown, shell…), en JetBrains Mono avec les commentaires en italique. À droite, une **minimap** montre tout le fichier avec le nom de ses sections (`// #region`, `// MARK:`, `#pragma mark`) : un clic ou un glissement y mène. Guides d'indentation, curseur qui glisse, panneaux qui coulissent, et les *Éditeurs ouverts* au-dessus du projet, comme dans VS Code. Chacun se désactive dans les préférences (*Les plus utilisés* rassemble les réglages qu'on change le plus).

### Neovim et Neovide : les mêmes plugins

Activez le *Mode Neovim* (`Ctrl+Alt+N`, ou le bouton Neovim de la barre d'activité) et l'éditeur devient un vrai **Neovim** (`nvim --embed`), dessiné par VYRON. Comme c'est Neovim lui-même, tout fonctionne comme dans Neovide : votre `init.lua` ou `init.vim`, lazy.nvim, Treesitter, LSP, Telescope, votre thème, `NVIM_APPNAME`.

- VYRON trouve Neovim comme Neovide : `[neovim] path`, puis `$NEOVIM_BIN`, puis `neovim-bin` dans le `config.toml` de Neovide, puis le `PATH`.
- `g:neovide` est défini avant la lecture de votre configuration (désactivable avec `neovide_compatible = false`) : les blocs `if vim.g.neovide then … end` s'appliquent. `g:vyron` est défini aussi.
- `guifont` (polices et taille `:h`), `linespace`, `neovide_scale_factor`, `neovide_padding_*`, `neovide_cursor_animation_length` et `neovide_hide_mouse_when_typing` sont suivis ; la police du `config.toml` de Neovide sert quand `guifont` est vide.
- L'explorateur suit le fichier de Neovim ; ouvrir un fichier dans VYRON l'ouvre dans Neovim ; fermer VYRON laisse Neovim demander quoi faire des tampons non enregistrés (`:confirm qa`).

### Des réglages comme Visual Studio Code

Les *Préférences* (`Ctrl+,`) ont des parties (apparence, éditeur, fichiers, explorateur, Neovim, Visual Studio Code, disposition, raccourcis) et une recherche, et chaque réglage montre sa clé. Tout est aussi dans `settings.toml`, qui ne garde que ce qui diffère des valeurs par défaut.

- Votre `settings.json` de VS Code (Code, Code - OSS, VSCodium) est lu sous les réglages de VYRON, ainsi que le `.vscode/settings.json` d'un projet : `editor.tabSize`, `editor.insertSpaces`, `editor.fontSize`, `editor.lineNumbers`, `files.exclude`, `files.insertFinalNewline`, `files.trimTrailingWhitespace`, `window.zoomLevel`, `workbench.colorTheme` et `explorer.fileNesting.*`.
- **Imbrication des fichiers**, avec les règles de VS Code (`${capture}`, `${basename}`, `${extname}`, `${dirname}`) : `Cargo.lock` sous `Cargo.toml`, `main.js` sous `main.ts`, les README et licences sous `README.md`. Les règles se modifient dans les préférences (`explorer.file_nesting.patterns`).

À chaque envoi, la CI vérifie la mise en forme, lance Clippy et les tests (dont des tests qui pilotent la fenêtre : clics, touches, frappe), puis compile VYRON pour **Linux, Windows et macOS (Apple silicon et Intel)**. Les programmes sont joints à l'exécution, dans *Actions → CI → Artifacts*.

## Travailler depuis un téléphone uniquement

Modifiez un fichier sur github.com (ou dans l'app GitHub), puis faites un commit sur n'importe quelle branche.
Le reste est automatique :

1. **La CI** installe Rythme et Facile. Elle lance `facile check site` et `facile test site`, puis essaie l'export statique.
2. Si tout passe, la branche est **fusionnée dans `master` toute seule**. Une branche dont le nom commence par `wip/` est seulement testée.
3. **GitHub Pages** est publié depuis `master`.

### À faire une seule fois

- *Settings → Pages → Source* : **GitHub Actions**.

## Sur un ordinateur (facultatif)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # export statique dans dist/
```

© 2026 Maxime Nathan Lestage. Tous droits réservés : voir [LICENSE](LICENSE).
