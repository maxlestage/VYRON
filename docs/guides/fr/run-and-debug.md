# Lancer, tester et déboguer

[English](../en/run-and-debug.md) · **Français** · [Español](../es/run-and-debug.md) · [Tous les guides](../../../README.fr.md#guides)

## Le terminal

`` Ctrl+` `` ouvre votre shell dans le dossier du projet ; `` Ctrl+Maj+` `` en ouvre un autre. La flèche à côté de `+` choisit un autre shell. `Ctrl+Maj+5` divise le terminal, `Ctrl+F` cherche dans sa sortie, `Ctrl+clic` sur `src/main.rs:12:5` ouvre le fichier à cette ligne.

Un programme qui veut écrire dans votre presse-papiers demande d'abord.

## Les tâches

VYRON reconnaît de quoi un projet est fait à ses fichiers, et propose de le construire, de le tester et de le lancer :

- Rust (`Cargo.toml`), JavaScript et TypeScript (`package.json`, avec npm, pnpm, yarn ou bun), Go, Python, Rythme et Facile ;
- C et C++ avec CMake, Java et Kotlin avec Maven ou Gradle, .NET, PHP avec Composer, Ruby, Swift, Dart et Flutter, Elixir, Zig ;
- un `Makefile`, un `justfile`, et en dernier les scripts Shell à la racine et dans `scripts` dont la première ligne dit ce qui les lance (`#!/bin/sh`).

**Les sous-projets comptent aussi** : un `package.json` dans `site/` ou un `go.mod` dans `services/api/` donnent leurs tâches, lancées dans leur dossier, qui est écrit à côté du nom. Si le dossier ouvert n'a rien pour construire, VYRON prend le projet du fichier ouvert, sinon le seul qu'il trouve, sinon il vous montre la liste. Il regarde quatre niveaux de dossiers et vingt-quatre projets au plus, et laisse de côté un dossier qui est un autre dépôt Git.

- `Ctrl+Maj+B` compile ; *Lancer les tests* lance les tests ; *Lancer une tâche…* liste tout ; *Relancer la dernière tâche* relance la dernière.
- L'onglet d'une tâche dit comment elle a fini : *Réussi*, *Échec* ou *Arrêté*, avec sa durée. `Entrée` y ouvre un shell ; *Work Journal* le garde aussi. Avec Nushell, WSL ou un autre shell que bash, zsh, fish, sh, ksh, PowerShell et cmd, VYRON ne sait pas le dire et n'affiche rien.
- Vos propres tâches vont dans `.vyron/tasks.toml` :

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run ou other
```

**La bonne version des outils.** Avant une tâche de Rust, Node.js, Python ou Go, VYRON lit la version que le projet demande (`rust-toolchain.toml`, `Cargo.toml`, `.nvmrc`, `package.json`, `.python-version`, `pyproject.toml`, `go.mod`, `.tool-versions`…) et la compare à celle qui serait lancée. Si elle n'est pas là, il le dit avant l'échec, avec la commande qui l'installe quand il la connaît. Rien ne s'installe sans votre accord ; *Lancer quand même* vaut jusqu'à la fermeture. *Outils et versions du projet* (palette) montre tout d'un coup.

**Debug ou Release** se choisit une fois par projet, dans cette même fenêtre ou avec *Changer de profil : Debug ou Release*. Le choix vaut pour les tâches de Cargo, CMake, .NET, Swift et Zig ; la barre d'état écrit *Release* tant qu'il est là. Les enchaînements et le débogueur ne changent pas.

## Tout vérifier en un geste

*Outils › Enchaînements* lance plusieurs étapes l'une après l'autre (mise en forme, analyse, secrets, tests, construction) et s'arrête à la première qui échoue. Le projet les écrit dans `vyron.workflow.toml`, à sa racine ; s'il n'en a pas, la fenêtre vous en propose un, fait de ce que le projet sait déjà faire.

```toml
format = 1

[[workflow]]
id = "verify"
name = "Tout vérifier"

[[workflow.step]]
id = "secrets"
check = "secrets"

[[workflow.step]]
id = "tests"
task = "cargo: test"

[[workflow.step]]
id = "build"
run = "cargo build --release"
```

- Une étape porte `run` (une commande), `task` (une tâche du projet) ou `check` (un contrôle de VYRON : `secrets` ou `security`). Avec `needs = ["tests"]`, elle attend l'étape nommée plutôt que celle du dessus.
- Des étapes qui n'attendent pas les mêmes avancent en même temps. `limit = "10m"` arrête une commande trop longue, `tries = 3` lui donne trois essais, `when = "failed"` ou `"always"` la lance après un échec, `on = ["linux"]` la garde pour un système.
- Une étape avec `ask = "Publier ?"` attend votre accord, et seul votre clic le donne. Avec `keys = ["SHOP_TOKEN"]`, sa commande reçoit une clé que vous collez une fois : elle reste dans le trousseau de votre système, pour ce projet, et elle est masquée dans tout ce que les étapes écrivent. Si la commande change, VYRON vous la montre avant de lui donner la clé.
- Avec `start = ["save", "commit"]` dans l'enchaînement, une case *Démarrer tout seul* apparaît. Cochée, il part quand vous enregistrez ou quand vous faites un commit dans VYRON ; jamais pour ce qu'un agent ou lui-même écrit, ni dans un dossier non approuvé. Si ses étapes changent, VYRON attend que vous cochiez de nouveau.
- Une étape qui dit ce qu'elle lit, `files = ["src", "*.toml"]`, n'est pas refaite tant que ces fichiers sont les mêmes : elle est dite « inchangée ». `makes = ["dist"]` nomme ce qu'elle fabrique ; si cela manque, elle repart. Au moindre doute, elle est refaite, et la fenêtre dit pourquoi. *Tout refaire* relance tout.
- Une étape qui dit où elle écrit, `writes = ["target"]`, travaille à l'abri : elle lit le projet sauf ses fichiers privés, aucun de vos autres fichiers, et n'écrit que là. Elle n'a Internet qu'avec `internet = true` : téléchargez dans une étape, construisez dans la suivante. Sous Windows, et avec un Linux d'avant 6.2, ce mur n'existe pas : l'étape n'est pas lancée, et le dit.
- Une étape dans la liste montre ce qu'elle a écrit ; un secret trouvé mène à sa ligne.
- Un fichier faux, ou dont les étapes s'attendent en rond, ne lance rien : chaque erreur est montrée avec sa ligne, et un clic y mène.
- VYRON fermé au milieu, ou l'enchaînement arrêté par vous : *Reprendre* repart de l'étape coupée, sans refaire ce qui était fini. Si un fichier du projet a changé depuis, VYRON le dit. *Historique* montre les cinquante derniers, avec ce que leurs étapes ont écrit ; les secrets reconnus y sont masqués.
- Si le fichier a changé depuis que vous l'avez vu, VYRON montre le nouveau et attend que vous relanciez.

## Déboguer

1. Cliquez dans la marge (ou `F9`) pour poser un point d'arrêt.
2. `F5` compile et démarre le programme sous le débogueur (lldb-dap ou GDB pour Rust, C et C++, debugpy pour Python, Delve pour Go, celui de Rythme pour Rythme). Il n'attend pas les symboles que le système voudrait télécharger d'Internet avec LLDB ; pour les avoir, nommez leur serveur dans votre `~/.lldbinit`.
3. Quand il s'arrête, le panneau *Débogage* montre les variables, la pile d'appels et une console ; les valeurs s'écrivent aussi au bout des lignes.
4. `F10`, `F11`, `Maj+F11` passent par-dessus, entrent, sortent ; `F6` met en pause, `Maj+F5` arrête.

### Quand le programme plante

Il s'arrête de lui-même là où l'erreur s'est produite, sans point d'arrêt : une exception que rien ne rattrape en Python ou en C++, un accès interdit à la mémoire ou une division par zéro en C, un `panic!` en Rust, un `panic` en Go, une erreur en Rythme. La raison est écrite au bout de la ligne et en haut du panneau, et vous pouvez regarder les variables.

En Python et en C++, cochez *S'arrêter aussi sur les erreurs que le programme rattrape* pour voir chaque erreur dès qu'elle est lancée. La case agit aussitôt, même pendant que le programme tourne ; avec GDB, VYRON le met en pause un court instant pour cela, puis le relance.

### Donner des arguments au programme

Tapez-les dans le champ *Arguments de…* du panneau *Débogage*, avant `F5`. VYRON les retient pour chaque programme de chaque projet, dans ses propres fichiers et non dans votre projet : n'y mettez pas de mot de passe.

- Un argument qui contient des espaces va entre guillemets : `--nom "Nora Petit"` ou `--nom 'Nora Petit'`.
- Un `\` reste un `\`, comme dans `C:\boutique\prix.csv`. Écrivez `\"` pour donner un guillemet au programme. Entre guillemets, doublez le `\` de la fin : `"C:\mes prix\\"`.
- Tout le reste arrive tel quel : `*`, `$HOME` et `~` ne sont pas remplacés. C'est pareil sur Linux, macOS et Windows.

### Rust

`F5` lance le programme du paquet, ou bien l'exemple ou le programme de `src/bin` qui est ouvert. Dans un fichier de `tests/`, et dans un fichier avec des tests d'une bibliothèque sans programme, il lance les tests du fichier, l'un après l'autre. Dans un paquet qui a un programme, c'est le programme qui se lance, même depuis un fichier avec des tests.

### Python

VYRON lance votre programme avec l'environnement du projet (`.venv`, `venv` ou `env`, à côté du fichier ou plus haut dans le projet), sinon avec le Python de l'ordinateur. Le débogueur, `debugpy`, peut être installé dans l'un ou dans l'autre ; s'il manque, VYRON donne la commande à taper. Si l'environnement ne démarre plus, par exemple après une mise à jour de Python, il vous le dit et donne la commande qui le refait.

Dans un fichier de tests (`test_*.py`), `F5` lance ses tests : avec pytest si le projet s'en sert, sinon avec `unittest`, fourni avec Python.

Les autres programmes Python que le vôtre démarre tournent normalement, sans s'arrêter aux points d'arrêt.

### Go

`F5` compile et lance le paquet du fichier ouvert, s'il est un programme (`package main`) ; dans un fichier `_test.go`, il lance les tests du paquet. Dans une bibliothèque, il vous demande d'ouvrir l'un ou l'autre. Il faut Go et son débogueur, Delve : s'il en manque un, ou s'il est trop ancien, VYRON vous dit comment l'installer.

### Rythme

`F5` lance le fichier ouvert avec le débogueur de Rythme. Il lance des programmes, pas des tests : dans un fichier qui n'a que des tests, VYRON donne la commande qui les lance.

## Les tests

*Comprendre › Test Radar* (`Ctrl+Alt+Q`) lance les tests et garde leur histoire : le test qui vient de casser, les instables, les plus lents. Il se sert de l'outil de votre projet, et lit ce qu'il écrit ou son rapport : `cargo test`, `rythme test`, `facile test`, `go test`, pytest ou `unittest`, Jest, Vitest, Mocha, Node, Bun, bats, Maven, Gradle, .NET, PHPUnit, RSpec, Minitest, Swift, Dart, Mix, Zig et CTest.

*Lancer ce test seul* n'exécute que le test choisi ; *Relancer les échecs*, seulement ceux qui ont échoué. Les chiffres du haut restent ceux de tous les tests. Un bouton absent veut dire que l'outil ne sait pas désigner ce test : c'est le cas de Zig. Un test à plusieurs valeurs repart avec toutes ses valeurs.

Les tests que vous y lancez reçoivent vos variables, clés comprises ; ceux que lance l'agent ne reçoivent pas vos clés.

Dans l'éditeur, cliquez sur *Lancer le test* au bout de sa ligne : il s'exécute dans le terminal. Avec la palette, *Test Radar : lancer le test à cette ligne* lance celui où est le curseur et montre son résultat dans Test Radar. Un test dont le nom est fabriqué pendant l'exécution n'a pas ce bouton.

Les scripts Shell se testent avec bats, quand le projet a des fichiers `.bats`. Pour vérifier un script, l'agent le lit avec `bash -n`, et avec ShellCheck s'il est installé : il ne lance jamais le script lui-même pour cela. Windows n'a pas de shell de ce genre : Git pour Windows en apporte un, et VYRON s'en sert.

## Essayer, prévisualiser, mesurer

- *Outils › Code Playground* (`Ctrl+Alt+X`) exécute un bout de code dans une quinzaine de langages, sans projet.
- *Affichage › Aperçu web en direct* sert une page HTML qui suit ce que vous tapez. Les fichiers cachés (`.env`, `.git`) ne sont jamais servis.
- Un notebook (`.ipynb`) exécute ses cellules avec le Python du projet : `Maj+Entrée`.
- *Outils › Performance Observatory* (`Ctrl+Alt+E`) mesure une commande ; *Outils › Build Flow* (`Ctrl+Alt+U`) dessine une compilation Rust. Si autre chose tournait dans le projet pendant ce temps, ils le disent : ces chiffres ne se comparent pas à d'autres. Vous pouvez fermer leur fenêtre, ou passer à un autre projet pendant trente minutes au plus : la barre d'état dit quand c'est fini.
