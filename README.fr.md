# VYRON — The IDE that understands your code.

[English](README.md) · **Français** · [Español](README.es.md)

![Le logo de VYRON](assets/icons/vyron-128.png)

**VYRON** est un éditeur de code écrit en Rust, pour Linux, Windows et macOS. Il vous aide à écrire, lancer et comprendre le code, ne dépend d'aucun autre éditeur, et garde votre travail sur votre ordinateur.

**Site :** https://maxlestage.github.io/VYRON/ · **Essayer :** [installer une version d'essai](docs/guides/fr/install.md)

VYRON s'utilise déjà, mais aucune version officielle n'est encore publiée : chaque modification donne une version d'essai. La [feuille de route](docs/feuille-de-route-4.0.md) compte dix phases ; la première, la phase 0, est en cours : finir ce qui est commencé et corriger les défauts connus.

## Ce qu'il fait

- **Des outils qui lisent votre projet** : sa santé dès l'accueil et jour après jour, ses points chauds, qui sait quoi, les dépendances, les bases de données, la sécurité. [Comprendre un projet](docs/guides/fr/understand-a-project.md)
- **Un éditeur bien à lui**, rapide sur les gros fichiers : plusieurs curseurs, repliage, vue divisée, 77 langages colorés, 35 thèmes. [Éditer le code](docs/guides/fr/edit.md)
- **Des serveurs de langage** pour une soixantaine de langages, installés quand vous le demandez, **et un débogueur** pour Rust, C, C++, Python, Go, Rythme, JavaScript et TypeScript. [Langages](docs/guides/fr/languages.md), [lancer et déboguer](docs/guides/fr/run-and-debug.md)
- **Git dans l'éditeur** : les modifications dans la marge, une seule modification indexée, l'historique, le rebase, les conflits. [Git](docs/guides/fr/git.md)
- **Projets en ligne** : un projet se choisit dans la liste des vôtres (GitHub, GitLab, Gitea, Forgejo, Bitbucket, Azure DevOps) ou s'ouvre par son adresse, et se publie sans le cloner, même quand d'autres l'ont changé entre-temps. Les projets gardés sur votre ordinateur sont dans une liste : vous les mettez à jour ou les retirez sans perdre votre travail. Se connecter et publier n'ont pas encore été essayés avec un vrai compte, ni ouvrir un projet sur les vrais sites de Forgejo, Bitbucket et Azure DevOps. [Git](docs/guides/fr/git.md)
- **Demandes de fusion** de GitHub, GitLab, Gitea et Forgejo : lues fichier par fichier, commentées à la ligne, approuvées, fusionnées après votre accord. Essayées sur des sites imités, pas encore avec un vrai compte. [Demandes de fusion](docs/guides/fr/merge-requests.md)
- **Une équipe, avec un serveur à vous** (`vyron-server`) : qui est sur le projet maintenant, et ses notes réunies au moment où elles s'écrivent, ses fichiers fabriqués, une console pour le téléphone, et des ordinateurs qui lancent ses enchaînements. VYRON marche sans lui. Essayé sur un seul ordinateur, pas encore par une vraie équipe. [Travailler en équipe](docs/guides/fr/team.md)
- **L'IA de votre choix**, gratuite, locale ou payante, et un agent qui prouve ses corrections par les tests. [IA](docs/guides/fr/ai.md)
- **De l'aide partout** : `F1` ouvre le guide intégré à VYRON, en français, en anglais ou en espagnol.

## Guides

Un guide court par tâche.

**Commencer**

- [Installer VYRON](docs/guides/fr/install.md)
- [Premiers pas](docs/guides/fr/first-steps.md)
- [Réglages, thèmes et confort](docs/guides/fr/settings.md)

**Écrire**

- [Éditer le code](docs/guides/fr/edit.md)
- [Vous repérer](docs/guides/fr/find.md)
- [Écrire du Markdown](docs/guides/fr/markdown.md)
- [Éditer avec Neovim](docs/guides/fr/neovim.md)

**Construire et livrer**

- [Langages et serveurs de langage](docs/guides/fr/languages.md)
- [Lancer, tester et déboguer](docs/guides/fr/run-and-debug.md)
- [Les tests](docs/guides/fr/tests.md)
- [Déployer, et revenir en arrière](docs/guides/fr/deploy.md)
- [Travailler avec Git](docs/guides/fr/git.md)
- [Demandes de fusion](docs/guides/fr/merge-requests.md)
- [Travailler en équipe](docs/guides/fr/team.md)
- [Travailler sur une autre machine](docs/guides/fr/another-computer.md) (essai)
- [Travailler dans le conteneur du projet](docs/guides/fr/dev-container.md) (début)
- [Travailler avec l'IA](docs/guides/fr/ai.md)

**Aller plus loin**

- [Comprendre un projet](docs/guides/fr/understand-a-project.md)
- [Les outils du quotidien](docs/guides/fr/everyday-tools.md)
- [Bases de données](docs/guides/fr/databases.md)
- [Vérifier la sécurité](docs/guides/fr/security.md)
- [Les extensions](docs/guides/fr/extensions.md)
- [Votre première extension](docs/guides/fr/first-extension.md)
- [Écrire une extension](docs/guides/fr/write-an-extension.md)
- [Une extension en Go](docs/guides/fr/extension-in-go.md)
- [Montrer un panneau depuis une extension](docs/guides/fr/extension-panels.md)
- [Une extension comme étape d'un enchaînement](docs/guides/fr/extension-checks.md)
- [Une extension qui parle à un service](docs/guides/fr/extension-services.md)
- [Une extension qui apporte des thèmes](docs/guides/fr/extension-themes.md)
- [Signer une extension](docs/guides/fr/sign-an-extension.md)
- [Proposer une extension](docs/guides/fr/propose-an-extension.md)

**Aide et participation**

- [Signaler un bug](docs/guides/fr/report-a-bug.md)
- [Construire VYRON et son site](docs/guides/fr/contribute.md)

## Dans ce dépôt

- `crates/` : VYRON, en Rust (édition 2024), avec une interface dessinée par egui.
- `site/` : son site, écrit en [Rythme](https://github.com/maxlestage/Rythme) avec [Facile](https://github.com/maxlestage/Facile).
- `sdk/` : ce qu'il faut pour écrire une extension en Go.
- `scripts/` : les installateurs, les versions et les mesures, en shell et en Python.
- `docs/` : ces guides, la [feuille de route](docs/feuille-de-route-4.0.md), l'[architecture cible](docs/architecture-cible.md) et [les chiffres du jour](docs/chiffres.md).

Chaque envoi est mis en forme, vérifié et testé, puis construit pour chaque système ; voir [Construire VYRON et son site](docs/guides/fr/contribute.md).

© 2026 Maxime Nathan Lestage. Tous droits réservés : voir [LICENSE](LICENSE).
