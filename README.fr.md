# VYRON — Code without limits.

[English](README.md) · **Français** · [Español](README.es.md)

Le site de présentation de **VYRON**, l'IDE professionnel de nouvelle génération écrit exclusivement en Rust.
Le site lui-même est écrit **uniquement en [Rythme](https://github.com/maxlestage/Rythme)**, avec le framework web **[Facile](https://github.com/maxlestage/Facile)**.

**En ligne :** https://vyron-553d4a29519e.herokuapp.com/ (Heroku) · https://maxlestage.github.io/VYRON/ (GitHub Pages)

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

## Travailler depuis un téléphone uniquement

Modifiez un fichier sur github.com (ou dans l'app GitHub), puis faites un commit sur n'importe quelle branche.
Le reste est automatique :

1. **La CI** installe Rythme et Facile. Elle lance `facile check site` et `facile test site`, puis essaie l'export statique.
2. Si tout passe, la branche est **fusionnée dans `master` toute seule**. Une branche dont le nom commence par `wip/` est seulement testée.
3. **GitHub Pages** est publié depuis `master`.

### À faire une seule fois

- *Settings → Pages → Source* : **GitHub Actions**.
- *Heroku* : le site est aussi servi par Facile lui-même sur Heroku (app `vyron`). `scripts/deploy-heroku.sh` met le programme `facile` prêt à l'emploi et le site dans un slug, puis l'envoie par la Platform API : rien n'est compilé sur Heroku.
  - Pour que chaque mise à jour de `master` soit déployée, ajoutez le secret `HEROKU_API_KEY` dans *Settings → Secrets and variables → Actions*. Pour l'obtenir, ouvrez Heroku, puis *Account settings → API Key*.
  - La variable `HEROKU_APP_NAME` est facultative.

## Sur un ordinateur (facultatif)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # export statique dans dist/
```

© 2026 Maxime Nathan Lestage
