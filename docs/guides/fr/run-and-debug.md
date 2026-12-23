# Lancer, tester et déboguer

[English](../en/run-and-debug.md) · **Français** · [Español](../es/run-and-debug.md) · [Tous les guides](../../../README.fr.md#guides)

## Le terminal

`` Ctrl+` `` ouvre votre shell dans le dossier du projet ; `` Ctrl+Maj+` `` en ouvre un autre. La flèche à côté de `+` choisit un autre shell. `Ctrl+Maj+5` divise le terminal, `Ctrl+F` cherche dans sa sortie, `Ctrl+clic` sur `src/main.rs:12:5` ouvre le fichier à cette ligne.

Un programme qui veut écrire dans votre presse-papiers demande d'abord.

## Les tâches

VYRON trouve ce que le projet sait faire : `Cargo.toml`, les scripts de `package.json`, un `Makefile`, un `justfile`, `go.mod`, `rythme.toml`, une application Facile (`app.ry`).

- `Ctrl+Maj+B` compile ; *Lancer les tests* lance les tests ; *Lancer une tâche…* liste tout ; *Relancer la dernière tâche* relance la dernière.
- Vos propres tâches vont dans `.vyron/tasks.toml` :

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run ou other
```

## Déboguer

1. Cliquez dans la marge (ou `F9`) pour poser un point d'arrêt.
2. `F5` compile et démarre le programme sous le débogueur (lldb-dap ou GDB pour Rust, C et C++, debugpy pour Python, celui de Rythme pour Rythme).
3. Quand il s'arrête, le panneau *Débogage* montre les variables, la pile d'appels et une console ; les valeurs s'écrivent aussi au bout des lignes.
4. `F10`, `F11`, `Maj+F11` passent par-dessus, entrent, sortent ; `F6` met en pause, `Maj+F5` arrête.

## Les tests

*Comprendre › Test Radar* (`Ctrl+Alt+Q`) lance les tests et garde leur histoire : le test qui vient de casser, les instables, les plus lents.

## Essayer, prévisualiser, mesurer

- *Outils › Code Playground* (`Ctrl+Alt+X`) exécute un bout de code dans une quinzaine de langages, sans projet.
- *Affichage › Aperçu web en direct* sert une page HTML qui suit ce que vous tapez. Les fichiers cachés (`.env`, `.git`) ne sont jamais servis.
- Un notebook (`.ipynb`) exécute ses cellules avec le Python du projet : `Maj+Entrée`.
- *Outils › Performance Observatory* (`Ctrl+Alt+E`) mesure une commande ; *Outils › Build Flow* (`Ctrl+Alt+U`) dessine une compilation Rust.
