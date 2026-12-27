# Travailler sur une autre machine

[English](../en/another-computer.md) · **Français** · [Español](../es/another-computer.md) · [Tous les guides](../../../README.fr.md#guides)

*Fichier › Ouvrir un dossier sur une autre machine (SSH)…* ouvre un dossier d'un serveur. L'interface reste sur votre ordinateur, et rien n'est installé là-bas.

**C'est un essai.** Vous pouvez lire, modifier, enregistrer, renommer et supprimer. Avec votre accord, la recherche, les terminaux et Git y travaillent. Les tâches et les serveurs de langage n'y sont pas encore possibles. Il a été essayé avec un vrai serveur sous Linux ; pas encore depuis Windows ni macOS.

## Ouvrir

1. Tapez l'adresse, comme `nora@example.com:/srv/shop`, ou choisissez une machine de vos réglages SSH.
2. La première fois, VYRON montre l'empreinte de la machine. Comparez-la avec celle que donne la personne qui s'en occupe.
3. Si un mot de passe est demandé, il reste en mémoire jusqu'à la fermeture de VYRON. Il n'est jamais écrit.

VYRON se sert du programme `ssh` de votre système, avec vos clés et vos réglages.

## Modifier

- Un fichier vient quand vous l'ouvrez. Les noms grisés sont seulement sur l'autre machine.
- Ce que vous enregistrez est d'abord écrit ici, puis envoyé. La barre d'état dit quand c'est arrivé.
- Si la connexion tombe, continuez : tout part au retour, même si vous avez fermé VYRON entre-temps.
- Si quelqu'un a changé le fichier là-bas, rien n'est écrasé : comparez, gardez votre version ou prenez l'autre.

## Renommer et supprimer

- Renommer, déplacer et supprimer se fait d'abord là-bas : il faut être connecté.
- Il n'y a pas de corbeille sur l'autre machine, donc *Supprimer…* demande votre accord. Ce qui était déjà venu ici va dans la corbeille de cet ordinateur.
- Un fichier changé là-bas depuis qu'il est ici n'est ni renommé ni supprimé : ouvrez-le d'abord.
- Ce qui est ajouté, changé ou supprimé là-bas apparaît seul au bout de quelques secondes.

## Chercher

*Rechercher dans le projet* cherche dans les fichiers déjà ici. *Chercher aussi sur…*, ou Entrée, cherche dans tous les autres et apporte ceux qui contiennent le texte.

La première fois, VYRON demande s'il peut lancer des programmes là-bas : ce sont `find` et `grep`, qui ne changent rien. Votre accord vaut pour ce dossier seulement, terminaux et Git compris. Pour le retirer, cliquez sur la machine dans la barre d'état.

## Ouvrir un terminal

*Nouveau terminal* s'ouvre sur l'autre machine, dans le dossier du projet, avec le shell de votre compte. *Ouvrir un terminal ici*, dans l'explorateur, part du dossier choisi. Ce que vous y tapez s'exécute là-bas.

- Un mot de passe déjà donné n'est pas redemandé. S'il en faut un autre, la question vient dans une fenêtre, jamais dans le terminal.
- Si la connexion tombe, le terminal le dit et ce qui y tournait s'arrête. Entrée en ouvre un autre.
- Pour un terminal de cet ordinateur, choisissez son shell dans le menu à côté de *+*. Il s'ouvre dans votre dossier personnel.

## Utiliser Git

La vue Git, les différences et l'historique montrent le dépôt de l'autre machine. Préparer, valider, changer de branche, mettre de côté, recevoir et envoyer s'y font aussi, avec le Git installé là-bas et les réglages de votre compte.

- Enregistrez, puis validez : VYRON attend que vos fichiers soient arrivés avant de lancer Git.
- Après un changement de branche, les fichiers ouverts se mettent à jour seuls. Un texte que vous n'avez pas enregistré est gardé.
- Si Git a besoin d'un mot de passe pour envoyer, faites-le dans un terminal de l'autre machine.
- Le dépôt doit commencer dans le dossier ouvert. Réorganiser les commits se fait encore dans un terminal.

## La copie d'ici

Les fichiers ouverts sont gardés sur cet ordinateur, dans un dossier réservé à votre compte. Pour les effacer, ouvrez la même fenêtre et choisissez *Oublier…* à côté du dossier : rien ne change là-bas.

Une copie qui n'est pas ouverte pendant 30 jours s'efface d'elle-même, sauf si quelque chose y attend d'être envoyé.
