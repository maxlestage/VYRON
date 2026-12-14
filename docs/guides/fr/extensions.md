# Les extensions

[English](../en/extensions.md) · **Français** · [Español](../es/extensions.md) · [Tous les guides](../../../README.fr.md#guides)

## Installer

La pièce de puzzle (ou *Outils › Extensions*) liste les extensions installées, avec leurs permissions, un interrupteur et un bouton pour les retirer, puis le catalogue livré avec VYRON, installé en un clic. *Installer depuis un dossier…* prend un `extension.toml` et son `.wasm`.

Leurs commandes sont dans la palette ; elles agissent sur la sélection ou le mot du curseur.

## Sûres par construction

Chaque extension est un module WebAssembly dans un bac à sable Wasmtime : ni fichiers, ni réseau, ni horloge, ni processus, seulement ce que ses permissions accordent, demandées avant l'installation. Elle est arrêtée si elle dure trop ou prend trop de mémoire. Une empreinte est gardée à l'installation : une extension modifiée ensuite sur le disque est désactivée.

## En écrire une

Le SDK Rust est dans `crates/vyron-extension-sdk`, sans dépendance ; les extensions de `extensions/` servent d'exemples.

```sh
scripts/build-extensions.sh
```

Puis *Installer depuis un dossier…* dans VYRON. Ce que l'extension journalise s'affiche dans sa carte et dans le panneau *Sortie*.
