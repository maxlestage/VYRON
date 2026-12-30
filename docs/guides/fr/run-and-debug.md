# Lancer, tester et déboguer

[English](../en/run-and-debug.md) · **Français** · [Español](../es/run-and-debug.md) · [Tous les guides](../../../README.fr.md#guides)

## Le terminal

`` Ctrl+` `` ouvre votre shell dans le dossier du projet ; `` Ctrl+Maj+` `` en ouvre un autre. La flèche à côté de `+` choisit un autre shell. `Ctrl+Maj+5` divise le terminal, `Ctrl+F` cherche dans sa sortie, `Ctrl+clic` sur `src/main.rs:12:5` ouvre le fichier à cette ligne.

Un programme qui veut écrire dans votre presse-papiers demande d'abord.

## Les tâches

VYRON reconnaît de quoi un projet est fait à ses fichiers, et propose de le construire, de le tester et de le lancer :

- Rust (`Cargo.toml`), JavaScript et TypeScript (`package.json`, avec npm, pnpm, yarn ou bun), Go, Python, Rythme et Facile ;
- C et C++ avec CMake (ses *presets* aussi, ceux qui valent pour cet ordinateur), Java et Kotlin avec Maven ou Gradle, .NET, PHP avec Composer, Ruby, Swift, Dart et Flutter, Elixir, Zig ;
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

**La bonne version des outils.** Avant une tâche, des tests, une construction, un enchaînement ou un débogage en Rust, Node.js, Python ou Go, VYRON lit la version que le projet demande (`rust-toolchain.toml`, `.nvmrc`, `pyproject.toml`, `go.mod`…) et la compare à celle qui serait lancée. Si elle n'est pas là, il le dit avant l'échec, avec la commande qui l'installe quand il la connaît. Rien ne s'installe sans votre accord ; *Lancer quand même* vaut jusqu'à la fermeture. *Outils et versions du projet* (palette) montre tout d'un coup.

**Debug ou Release** se choisit une fois par projet, dans cette même fenêtre ou avec *Changer de profil : Debug ou Release*. Le choix vaut pour les tâches de Cargo, CMake, .NET, Swift et Zig ; la barre d'état écrit *Release* tant qu'il est là. Les enchaînements et le débogueur ne changent pas.

**Build Center.** *Outils › Build Center* construit et montre chaque erreur : un clic ouvre sa ligne. Une construction lancée avec `Ctrl+Maj+B` y arrive aussi. À côté, sa durée, et ce qui a changé depuis la précédente : erreurs nouvelles, erreurs qui n'apparaissent plus. Les soixante dernières sont gardées par projet, sur votre ordinateur, secrets masqués, jusqu'à *Oublier l'historique*. Il lit la plupart des langages de la liste plus haut ; si la construction échoue sans erreur reconnue, il montre les dernières lignes de l'outil.

## Tout vérifier en un geste

*Outils › Enchaînements* lance plusieurs étapes l'une après l'autre (mise en forme, analyse, secrets, tests, construction) et s'arrête à la première qui échoue. Elles y sont dessinées, reliées à ce qu'elles attendent ; un clic sur l'une montre ce qu'elle écrit, et *Changer* la règle ou la relie sans toucher au reste du fichier. Le projet les écrit dans `vyron.workflow.toml`, à sa racine ; s'il n'en a pas, la fenêtre vous en propose un, fait de ce que le projet sait déjà faire. *Ajouter un enchaînement* en crée d'autres.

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

- Une étape porte `run` (une commande), `task` (une tâche du projet), `check` (un contrôle de VYRON : `secrets` ou `security`) ou [`extension`](extension-checks.md) (une vérification d'une extension). Avec `needs = ["tests"]`, elle attend l'étape nommée plutôt que celle du dessus.
- Des étapes qui n'attendent pas les mêmes avancent en même temps. `limit = "10m"` arrête une commande trop longue, `tries = 3` lui donne trois essais, `when = "failed"` ou `"always"` la lance après un échec, `on = ["linux"]` la garde pour un système.
- Une étape avec `ask = "Publier ?"` attend votre accord, et seul votre clic le donne. Avec `keys = ["SHOP_TOKEN"]`, sa commande reçoit une clé que vous collez une fois : elle reste dans le trousseau de votre système, pour ce projet, et elle est masquée dans tout ce que les étapes écrivent. Si la commande change, VYRON vous la montre avant de lui donner la clé.
- Avec `start = ["save", "commit"]` dans l'enchaînement, une case *Démarrer tout seul* apparaît. Cochée, il part quand vous enregistrez ou quand vous faites un commit dans VYRON ; jamais pour ce qu'un agent ou lui-même écrit, ni dans un dossier non approuvé. Si ses étapes changent, VYRON attend que vous cochiez de nouveau.
- Une étape qui dit ce qu'elle lit, `files = ["src", "*.toml"]`, n'est pas refaite tant que ces fichiers sont les mêmes : elle est dite « inchangée ». `makes = ["dist"]` nomme ce qu'elle fabrique ; si cela manque, elle repart. `keep = ["dist"]` en garde chaque version, à comparer, vérifier ou reprendre dans *Fichiers gardés*, avec son commit, ses commandes et ses outils ; *Refaire pour comparer* dit si l'on obtient la même. Au moindre doute, elle est refaite, et la fenêtre dit pourquoi. *Tout refaire* relance tout.
- Une étape qui dit où elle écrit, `writes = ["target"]`, travaille à l'abri : elle lit le projet sauf ses fichiers privés, aucun de vos autres fichiers, et n'écrit que là. Elle n'a Internet qu'avec `internet = true` : téléchargez dans une étape, construisez dans la suivante. Sous Windows, et avec un Linux d'avant 6.2, ce mur n'existe pas : l'étape n'est pas lancée, et le dit.
- Une étape dans la liste montre ce qu'elle a écrit ; un secret trouvé mène à sa ligne. Avec `target = "production"`, l'enchaînement [déploie](deploy.md) : VYRON montre d'abord ce qui part, et retient ce qui est en place. Après trois exécutions, la fenêtre dit la durée habituelle, puis le temps qui reste, et donne des conseils : deux étapes à faire ensemble, une qui échoue une fois sur deux. Un conseil ouvre les réglages de l'étape ; seul *Enregistrer* écrit.
- Un fichier faux, ou dont les étapes s'attendent en rond, ne lance rien : chaque erreur est montrée avec sa ligne, et un clic y mène.
- VYRON fermé au milieu, ou l'enchaînement arrêté par vous : *Reprendre* repart de l'étape coupée, sans refaire ce qui était fini. Si un fichier du projet a changé depuis, VYRON le dit. *Historique* montre les cinquante derniers, avec ce que leurs étapes ont écrit ; les secrets reconnus y sont masqués.
- Si le fichier a changé depuis que vous l'avez vu, VYRON montre le nouveau et attend que vous relanciez.

## Déboguer

1. Cliquez dans la marge (ou `F9`) pour poser un point d'arrêt. Un clic droit dit quand il s'arrête : si une condition est vraie, à partir d'un certain passage, ou pour écrire un message sans s'arrêter (`total = {total}`).
2. `F5` compile et démarre le programme sous le débogueur (lldb-dap ou GDB pour Rust, C et C++, debugpy pour Python, Delve pour Go, celui de Rythme pour Rythme, Node.js pour JavaScript et TypeScript). Il n'attend pas les symboles que le système voudrait télécharger d'Internet avec LLDB ; pour les avoir, nommez leur serveur dans votre `~/.lldbinit`.
3. Quand il s'arrête, le panneau *Débogage* montre les variables, la pile d'appels et une console ; les valeurs s'écrivent aussi au bout des lignes.
4. `F10`, `F11`, `Maj+F11` passent par-dessus, entrent, sortent ; `F6` met en pause, `Maj+F5` arrête.
5. Un programme tourne déjà ? *Débogage › Se brancher sur un programme en cours* montre ceux de l'ordinateur, ceux du projet d'abord. Il s'arrête alors à vos points d'arrêt sans être relancé, et continue quand vous arrêtez le débogage ou fermez VYRON. Ce qu'il écrit reste dans son terminal. Rust, C, C++, Go, Python et Node.js ; Python demande GDB sur Linux. Si Linux refuse, VYRON donne la commande qui le permet.

### Quand le programme plante

Il s'arrête de lui-même là où l'erreur s'est produite, sans point d'arrêt : une exception que rien ne rattrape en Python, en C++, en JavaScript ou en TypeScript, un accès interdit à la mémoire ou une division par zéro en C, un `panic!` en Rust, un `panic` en Go, une erreur en Rythme. La raison est écrite au bout de la ligne et en haut du panneau, et vous pouvez regarder les variables.

En Python, C++, JavaScript et TypeScript, cochez *S'arrêter aussi sur les erreurs que le programme rattrape* pour voir chaque erreur dès qu'elle est lancée. La case agit aussitôt, même pendant que le programme tourne ; avec GDB, VYRON le met en pause un court instant pour cela, puis le relance.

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

### JavaScript et TypeScript

`F5` lance le fichier ouvert avec le Node.js de l'ordinateur, sans rien d'autre à installer. TypeScript demande Node.js 22.18 ou plus récent, ou l'outil `tsx` dans votre projet ; un fichier `.jsx` ou `.tsx` demande `tsx`, et VYRON donne la commande qui l'ajoute. Dans un fichier de tests, il lance ses tests avec Jest, Vitest, Mocha ou Node.js, selon le projet. Les pages ouvertes dans un navigateur ne sont pas déboguées, ni les autres programmes que le vôtre démarre.

### Rythme

`F5` lance le fichier ouvert avec le débogueur de Rythme. Il lance des programmes, pas des tests : dans un fichier qui n'a que des tests, VYRON donne la commande qui les lance.

## Les tests

*Comprendre › Test Radar* lance les tests, un seul ou seulement les échecs, montre les lignes qu'ils n'essaient pas et garde leur histoire : [la page des tests](tests.md).

## Essayer, prévisualiser, mesurer

- *Outils › Code Playground* (`Ctrl+Alt+X`) exécute un bout de code dans une quinzaine de langages, sans projet.
- *Affichage › Aperçu web en direct* sert une page HTML qui suit ce que vous tapez. Les fichiers cachés (`.env`, `.git`) ne sont jamais servis.
- Un notebook (`.ipynb`) exécute ses cellules avec le Python du projet : `Maj+Entrée`.
- *Outils › Performance Observatory* (`Ctrl+Alt+E`) mesure une commande ; *Outils › Build Flow* (`Ctrl+Alt+U`) dessine une compilation Rust. Si autre chose tournait dans le projet pendant ce temps, ils le disent : ces chiffres ne se comparent pas à d'autres. Vous pouvez fermer leur fenêtre, ou passer à un autre projet pendant trente minutes au plus : la barre d'état dit quand c'est fini.
- Dans la même fenêtre, l'onglet *Par fonction* dit quelle fonction de votre projet prend le temps de calcul, ou garde la mémoire, et mène à la ligne. VYRON lance la commande une fois, enregistrée par `samply` (le temps) ou `heaptrack` (la mémoire, sous Linux), à installer vous-même ; la fenêtre donne la commande. Avec `cargo run` ou `cargo test`, il compile d'abord à part, sans toucher vos compilations ; en C ou C++, compilez avec `-g`. Si Linux refuse l'enregistrement, seul un administrateur peut l'autoriser. Laissez le programme finir : l'arrêter abandonne l'enregistrement.
- **Savoir si vous avez ralenti une commande** : *Mesurer 8 fois*, à côté d'*Observer*, la lance huit fois de suite. Refaites-le après un changement : VYRON dit « 49 % de temps en plus », ou de mémoire, et depuis quel commit. En dessous de 10 %, ou si le hasard suffit à l'expliquer, il ne dit rien. *C'est voulu* fait repartir la comparaison de là. *Au fil du code* montre chaque état mesuré ; tout reste sur votre ordinateur, d'une session à l'autre, et demande un dépôt Git.
