# Langages et serveurs de langage

[English](../en/languages.md) · **Français** · [Español](../es/languages.md) · [Tous les guides](../../../README.fr.md#guides)

VYRON colore lui-même 77 langages, de Rust, Python et TypeScript à SQL, Dockerfile, GDScript et WGSL. Le JSON est lu sans aucun serveur : les erreurs sont expliquées, `Maj+Alt+F` le met en forme.

## Les serveurs de langage

Un serveur de langage lit votre code comme le compilateur. VYRON en démarre un par projet quand vous ouvrez un fichier : rust-analyzer, Pyright, gopls, le serveur de Rythme, clangd, typescript-language-server et ceux d'une soixantaine de langages.

**Il en manque un ?** Un bandeau le dit et propose **Installer** : la commande adaptée à votre ordinateur s'exécute dans le terminal, et le serveur démarre dès qu'il est là. *Plus tard* le fait taire.

En Python, Pyright lit ce qui est installé dans l'environnement du projet (`.venv`, `venv` ou `env`).

## Ce qu'il apporte

- Les erreurs à la frappe, listées dans *Problèmes* (`Ctrl+Maj+M`) ; `F8` va à la suivante.
- Des suggestions (`Ctrl+Espace`) et la signature de l'appel.
- `Ctrl+.` propose des corrections : importer un nom, extraire une fonction…
- `F2` renomme partout ; renommer un fichier dans l'explorateur met à jour ses imports.
- `Maj+Alt+F` met en forme (ou à chaque enregistrement : *Mettre en forme à l'enregistrement*) ; `Maj+Alt+O` range les imports. Le serveur de Python ne met pas en forme : une fois `ruff` installé (dans l'environnement du projet ou sur l'ordinateur), VYRON s'en sert. Pour les scripts Shell, ShellCheck trouve les erreurs et `shfmt` met en forme : VYRON dit lequel manque et comment l'installer.
- Des indications grises dans le texte (types, noms des paramètres) et, au bout de la ligne d'un `main` ou d'un test, de quoi le lancer.
- `F12`, `Maj+F12`, `Ctrl+F12`, `Maj+Alt+H` mènent à la définition, aux utilisations, aux implémentations, aux appels.

Chacun se désactive dans les préférences (`editor.inlay_hints`, `editor.code_lens`…).

## Sans serveur

En Rust, en Rythme, en Go et en Python, VYRON propose lui-même de lancer le programme ou un test, au bout de sa ligne ; un script dont la première ligne dit ce qui le lance (`#!/bin/sh`, `#!/usr/bin/env python3`…) se lance depuis cette ligne.

Les mots des fichiers ouverts sont proposés, les chemins se complètent dans les chaînes et les liens, et un fichier déposé avec `Maj` enfoncée s'écrit comme le langage le veut (`<img src="…">`, `import … from "…"`).
