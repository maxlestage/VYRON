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
  vyron-ui          la fenêtre : menus, explorateur, onglets, éditeur, panneaux, palette, préférences
  vyron-app         le programme `vyron`
themes/             VYRON Dark, VYRON Light, VYRON Aurora
```

Ce qui fonctionne aujourd'hui : ouvrir un dossier ou des fichiers (aussi par glisser-déposer), parcourir le projet, éditer avec annuler et rétablir, enregistrer sans jamais laisser de fichier à moitié écrit, garder l'encodage et les fins de ligne de chaque fichier, la palette de commandes (`Ctrl+Maj+P`), les préférences, trois thèmes, trois langues, des panneaux qu'on redimensionne et qu'on masque, une confirmation avant de perdre des modifications. Les emplacements des phases suivantes (terminal, Git, débogueur, IA…) sont déjà dans la fenêtre, chacun indiquant la phase qui l'apporte.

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
