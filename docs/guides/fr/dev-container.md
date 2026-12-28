# Travailler dans le conteneur du projet

[English](../en/dev-container.md) · **Français** · [Español](../es/dev-container.md) · [Tous les guides](../../../README.fr.md#guides)

Beaucoup de projets décrivent leur environnement dans un fichier `.devcontainer/devcontainer.json` : quels outils, dans quelles versions. VYRON démarre cet environnement avec Docker. Rien d'autre à installer, et vos fichiers restent sur votre ordinateur.

**C'est un début.** Les terminaux et les tâches s'y lancent. Les serveurs de langage, le débogueur, Test Radar, Build Center, les enchaînements et l'agent se servent encore des outils de votre ordinateur. Il a été essayé avec un vrai Docker sous Linux ; pas encore sous Windows ni macOS.

## Démarrer

1. Il faut Docker, démarré.
2. Ouvrez le projet. S'il décrit un conteneur, *Conteneur* apparaît dans la barre d'état : cliquez dessus, ou passez par *Outils › Conteneur de développement*.
3. Lisez ce qu'il demande, puis *Démarrer*. La première fois, l'image se télécharge ou se fabrique : cela peut durer plusieurs minutes, et vous pouvez continuer à travailler.

Rien ne démarre sans ce clic, ni dans un dossier que vous n'avez pas approuvé.

## Lire ce qu'il demande

La fenêtre montre d'abord ce qui touche votre ordinateur :

- une commande lancée chez vous, hors du conteneur ;
- un dossier de votre ordinateur que le conteneur pourrait lire et changer ;
- une de vos variables, dont seul le nom est affiché ;
- un port ouvert, et un droit que les conteneurs n'ont pas d'habitude.

Un triangle marque ce qui mérite une vraie lecture. Si l'image demande plus que la description, elle ne l'a pas, et la fenêtre le dit.

## Y travailler

- *Nouveau terminal* et les tâches s'ouvrent dans le conteneur. Son nom est sur l'onglet, et en vert dans la barre d'état.
- Pour un terminal de votre ordinateur, choisissez son shell dans le menu à côté de *+*.
- Un fichier nommé par un programme du conteneur s'ouvre d'un clic, à sa place ici.
- Ce que vous créez dans le conteneur vous appartient aussi ici.

## Arrêter, refaire, supprimer

- *Arrêter* garde ce qui a été installé dans le conteneur. Quand vous fermez VYRON, il s'arrête aussi, sauf si le projet demande le contraire.
- *Refaire* suit une description qui a changé. Ce que vous y aviez installé à la main est perdu.
- *Supprimer* enlève le conteneur et l'image faite pour lui. Aucun des trois ne touche aux fichiers du projet.

## Ce qui n'est pas encore suivi

- Les projets faits de plusieurs conteneurs avec Compose : VYRON le dit, et ne démarre rien.
- Les *features*, ces outils ajoutés par la description : la fenêtre les nomme, le conteneur démarre sans eux.
- Podman, et un projet qui se trouve sur une autre machine.
