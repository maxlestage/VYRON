# Travailler dans le conteneur du projet

[English](../en/dev-container.md) · **Français** · [Español](../es/dev-container.md) · [Tous les guides](../../../README.fr.md#guides)

Beaucoup de projets décrivent leur environnement dans un fichier `.devcontainer/devcontainer.json` : quels outils, dans quelles versions. VYRON démarre cet environnement avec Docker ou Podman. Rien d'autre à installer, et vos fichiers restent sur votre ordinateur.

**C'est un début.** Les terminaux, les tâches, les tests, Build Center, les enchaînements, les commandes de l'agent de VYRON, les serveurs de langage et le débogueur s'y lancent, et ce que vous mesurez y est mesuré. Les agents externes se servent encore des outils de votre ordinateur. Il a été essayé avec un vrai Docker sous Linux ; pas encore sous Windows ni macOS.

## Démarrer

1. Il faut Docker, démarré, ou Podman. Si les deux sont là, VYRON prend Docker.
2. Ouvrez le projet. S'il décrit un conteneur, *Conteneur* apparaît dans la barre d'état : cliquez dessus, ou passez par *Outils › Conteneur de développement*.
3. Lisez ce qu'il demande, puis *Démarrer*. La première fois, l'image se télécharge ou se fabrique : cela peut durer plusieurs minutes, et vous pouvez continuer à travailler.

Rien ne démarre sans ce clic, ni dans un dossier que vous n'avez pas approuvé.

## Lire ce qu'il demande

La fenêtre montre d'abord ce qui touche votre ordinateur :

- une commande lancée chez vous, hors du conteneur ;
- un dossier de votre ordinateur que le conteneur pourrait lire, et changer si rien ne l'en empêche ;
- une de vos variables, dont seul le nom est affiché ;
- un port ouvert, et un droit que les conteneurs n'ont pas d'habitude.

Un triangle marque ce qui mérite une vraie lecture. Si l'image demande plus que la description, elle ne l'a pas, et la fenêtre le dit.

Les outils que la description ajoute (*features*) sont nommés aussi. VYRON les télécharge quand vous démarrez, depuis l'adresse écrite, et les installe dans l'image. Si l'un d'eux demande plus à votre ordinateur que la description ne le dit, rien n'est fait : la liste s'allonge, et il faut cliquer à nouveau. Un projet qui garde un `devcontainer-lock.json` reçoit exactement les versions écrites dedans.

## Avec plusieurs conteneurs

Certains projets décrivent plusieurs conteneurs avec Compose : le site dans l'un, sa base de données dans l'autre. Vous travaillez dans celui que la description nomme ; les autres démarrent, s'arrêtent et disparaissent avec lui.

La fenêtre les nomme, et montre ce que chacun demande à votre ordinateur, une fois tous les fichiers Compose lus. Si cela change entre votre lecture et votre clic, rien ne démarre : la liste est mise à jour, et il faut cliquer à nouveau. Il faut « docker compose », qui vient avec Docker Desktop.

## Avec Podman

Rien n'est à régler : ce que vous écrivez dans le conteneur vous appartient aussi ici, même sans droits d'administrateur. Trois différences :

- Un `Dockerfile` qui part d'un nom court (`FROM node:24`) peut être refusé : Podman ne sait pas toujours où chercher. Écrivez `docker.io/library/node:24`.
- Pour plusieurs conteneurs, il faut aussi « docker compose » (pas `podman-compose`), et le service de Podman : `systemctl --user enable --now podman.socket`.
- Sous Fedora et ses proches, la protection SELinux est levée pour ce conteneur, sinon il ne lirait pas le projet.

## Y travailler

- *Nouveau terminal* et les tâches s'ouvrent dans le conteneur. Son nom est sur l'onglet, et en vert dans la barre d'état.
- Pour un terminal de votre ordinateur, choisissez son shell dans le menu à côté de *+*.
- Un fichier nommé par un programme du conteneur s'ouvre d'un clic, à sa place ici.
- Ce que vous créez dans le conteneur vous appartient aussi ici.
- Test Radar, Build Center et les enchaînements suivent aussi, dès que le conteneur est rejoint. Leurs erreurs mènent toujours à vos fichiers.
- Performance Observatory et Build Flow mesurent ce qui se passe dans le conteneur ; le mot *Conteneur* le dit. Ces chiffres ne sont jamais comparés à ceux de votre ordinateur. Seul l'onglet *Par fonction* mesure encore ici.
- Si un serveur de langage est installé dans le conteneur, c'est lui qui complète et souligne : il connaît les bibliothèques de là-bas. *Aller à la définition* ouvre leur source, en lecture seule. Sinon VYRON garde celui de votre ordinateur, et la barre d'état le dit.
- Le débogueur (F5) lance votre programme dans le conteneur, et s'arrête sur vos fichiers. S'il n'y est pas installé, la console donne la commande : ajoutez-la à l'image pour ne pas recommencer. *Se brancher sur un programme en cours* montre aussi les programmes du conteneur, marqués *Conteneur* ; en arrêtant, le programme continue. Si le système refuse, ajoutez `"capAdd": ["SYS_PTRACE"]` à la description et refaites le conteneur : VYRON ne donne jamais ce droit de lui-même.
- Quand l'agent de VYRON travaille dans une copie du projet, un conteneur pareil est fait pour elle, avec ce que vous aviez installé, et supprimé à la fin. De vos fichiers, il ne voit que cette copie ; les volumes du projet n'y sont pas. Mais il a le même réseau : une commande que vous acceptez peut changer la base de données d'un autre conteneur.
- Une étape faite sur votre ordinateur est refaite dans le conteneur : ses outils sont d'autres outils.
- Une étape qui demande un abri (`writes` ou `internet`) n'y est pas lancée : VYRON n'en met pas dans un conteneur, et le dit.
- Les commandes que VYRON prépare sont celles du conteneur : le Python de son `.venv`, ses programmes, son shell. Un `.venv` créé sur votre ordinateur n'y marche pas : VYRON le laisse de côté, recréez-le là-bas.

## Arrêter, refaire, supprimer

- *Arrêter* garde ce qui a été installé dans le conteneur. Quand vous fermez VYRON, il s'arrête aussi, sauf si le projet demande le contraire.
- *Refaire* suit une description qui a changé. Ce que vous y aviez installé à la main est perdu.
- *Supprimer* enlève le conteneur et l'image faite pour lui. Les volumes qui ont un nom restent, avec les données d'une base par exemple. Aucun des trois ne touche aux fichiers du projet.

## Ce qui n'est pas encore suivi

- Un outil ajouté qui se trouve sur un registre privé : VYRON ne s'y connecte pas.
- Un projet qui se trouve sur une autre machine.
