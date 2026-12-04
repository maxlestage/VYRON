# VYRON — Code without limits.

**English** · [Français](README.fr.md) · [Español](README.es.md)

The presentation website of **VYRON**, the next-generation professional IDE written exclusively in Rust.
The site itself is written **only in [Rythme](https://github.com/maxlestage/Rythme)**, with the web framework **[Facile](https://github.com/maxlestage/Facile)**.

**Live:** https://vyron-553d4a29519e.herokuapp.com/ (Heroku) · https://maxlestage.github.io/VYRON/ (GitHub Pages)

## What is inside

- **16 pages per language**: the home page, 13 pages (features, languages, tools, AI, extensions, exclusives, architecture, performance, security, download, roadmap, FAQ, about), the legal notice and privacy. Each page has its own color, an animated hero, and links to the previous and next pages.
- **3 languages**: French (`/`), English (`/en/`), Spanish (`/es/`), with `hreflang`, a sitemap and a localized 404 page.
- **Mobile first**, with no horizontal scrolling at any width (checked from 320 px to desktop).
- **Lots of animations**, in CSS only: page-to-page transitions (View Transitions), where the icon of a card flies into the hero of its page; aurora, starfield, 3D letters, typing, counters, scroll-driven reveals, gauges, orbits, marquee. They all stop under `prefers-reduced-motion`.
- **4 live islands written in Rythme**, compiled to WebAssembly by Facile:
  - an editor that types Rust, RYTHME and Python code, with AI suggestions and a build;
  - a command palette;
  - an AI assistant that proposes a diff;
  - a theme switcher.
- **PWA**: a manifest, a service worker, an offline mode and installable icons.
- **A complete footer**: product, features, developers, ecosystem, platforms, legal pages and language switch.

```
site/
  app.ry            routes, PWA, robots.txt, sitemap.xml, /health
  textes.ry         every text, in fr / en / es
  accueil.ry        the home page
  produit.ry        the 13 pages of VYRON
  contenu.ry        their names, colors, titles, FAQ, download, about
  sections.ry       the sections the pages are made of
  mise_en_page.ry   header, mobile menu, footer, <head>
  pages.ry          legal notice, privacy, 404
  coloration.ry     code highlighting, on the server
  icones.ry         SVG icons and logo
  client/*.ry       the islands (editor, palette, assistant, themes)
  public/           CSS and images
  tests/            the tests (facile test site)
```

## Working from a phone only

Edit a file on github.com (or in the GitHub app), then commit on any branch.
Everything else is automatic:

1. **CI** installs Rythme and Facile. It runs `facile check site` and `facile test site`, then tries the static export.
2. If everything passes, the branch is **merged into `master` by itself**. A branch whose name starts with `wip/` is only tested.
3. **GitHub Pages** is published from `master`.

### One-time setup

- *Settings → Pages → Source*: **GitHub Actions**.
- *Heroku*: the site is also served by Facile itself on Heroku (app `vyron`). `scripts/deploy-heroku.sh` puts the ready-made `facile` program and the site in a slug and sends it through the Platform API: nothing is built on Heroku.
  - For each update of `master` to be deployed, add the secret `HEROKU_API_KEY` in *Settings → Secrets and variables → Actions*. To get it, open Heroku, then *Account settings → API Key*.
  - The variable `HEROKU_APP_NAME` is optional.

## On a computer (optional)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # static export in dist/
```

© 2026 Maxime Nathan Lestage
