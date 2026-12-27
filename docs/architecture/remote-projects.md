# Un projet sur une autre machine

*Étude et choix de P1-11 de la [feuille de route 4.0](../feuille-de-route-4.0.md), commencés le 27/12/2026. Ce qui est écrit : la connexion, l'échange des fichiers et la copie d'ici. Ce qui vient : l'enregistrement, la fenêtre.*

Vous ouvrez un dossier d'un serveur ; l'interface, elle, reste sur votre ordinateur. Rien n'est installé là-bas.

## Les trois choix

| Question | Réponse | Pourquoi |
|---|---|---|
| Comment se connecter ? | Par le programme `ssh` du système | Il connaît déjà vos machines, vos clés et vos rebonds, et le système le corrige. VYRON ne contient aucune cryptographie SSH |
| Un petit programme là-bas ? | Non | Tout serveur SSH échange déjà des fichiers par SFTP ; le reste se fait avec ce qui y est |
| Et si la connexion tombe ? | Ce que vous enregistrez est d'abord écrit ici, puis envoyé | L'envoi reprend au retour, si personne n'a changé le fichier là-bas |

## Ce qui a été mesuré

Vrai serveur `sshd` 9.6 et projet de 5 000 fichiers dans 300 dossiers, d'abord sans retard, puis avec un aller et retour de 50 ms.

| Action | 0 ms | 50 ms |
|---|---|---|
| Se connecter, prêt à échanger | 172 ms | 540 ms |
| Lister le projet, un dossier après l'autre | 128 ms | 61 s |
| Lister le projet, 64 dossiers à la fois | 27 ms | 1,2 s |
| Lire un fichier de 200 Ko | 1 ms | 204 ms |
| L'enregistrer à côté, puis le mettre à sa place | 1 ms | 306 ms |

Deux règles en viennent :

- les demandes partent ensemble, 64 à la fois ; l'une après l'autre, elles attendraient chacune le réseau ;
- un fichier s'écrit à côté, puis prend la place de l'ancien d'un coup. Écrit sur place, un fichier de 40 Mo coupé au milieu était perdu ; écrit à côté, l'ancien restait entier.

## La crate `vyron-ssh`

| Partie | Rôle |
|---|---|
| `address` | Lit `nora@atelier:/srv/boutique` et refuse un nom que `ssh` prendrait pour une option |
| `link` | Lance `ssh` pour un usage, et dit pourquoi il n'y a pas de connexion |
| `wire` | Parle SFTP, version 3 : lister, lire, écrire, renommer, enlever |
| `mirror` | Garde ici la liste du dossier et les fichiers ouverts |

### Ce qui n'est pas prêté à l'autre machine

Vos réglages de `ssh` sont suivis, comme dans un terminal : c'est votre fichier, pas celui du projet. Mais VYRON décide de ceci, quoi qu'ils disent :

- ni votre agent de clés, ni votre écran, ni un port de votre ordinateur ne sont ouverts à l'autre machine ;
- aucune commande n'est lancée ici ou là-bas par la connexion elle-même ;
- une connexion où plus rien ne répond s'arrête au bout de quinze secondes.

### Un serveur n'est pas cru sur parole

La taille d'un message, le numéro d'une réponse, le nombre de noms dans un dossier et le temps d'une réponse ont tous une limite. Un nom de fichier qui serait un chemin (`../ailleurs`) est refusé. Un serveur qui ment n'est plus écouté, et la connexion s'arrête.

## La copie d'ici

Un vrai dossier de votre ordinateur reçoit les fichiers que vous ouvrez, et la liste des autres. L'éditeur, l'historique et la recherche travaillent donc comme d'habitude. Il est réservé à votre compte, dans les données de VYRON.

| Fichier | Ce qu'il garde |
|---|---|
| `copy.json` | La machine et le dossier ; pour chaque fichier arrivé : sa taille, sa date et ses droits là-bas, et l'empreinte de son contenu |
| `list.json` | Les fichiers de là-bas à la dernière lecture, et ceux qui ne peuvent pas s'ouvrir ici |

- **Ce que vous avez changé ici n'est jamais remplacé.** L'empreinte le dit, même si VYRON s'est arrêté au milieu.
- **Un nom que votre système ne sait pas écrire est montré, sans s'ouvrir** : `a:b` sous Windows, deux noms qui ne diffèrent que par une majuscule sur un disque qui les confond.
- **Un lien est lu comme le fichier où il mène**, s'il reste dans le dossier. Aucun lien n'est créé ici.
- **Un fichier en train d'être écrit là-bas** est relu, trois fois au plus ; il n'est jamais gardé à moitié.
- Les dossiers cachés par vos réglages ne sont pas lus, ni `.git`. Au-delà de 100 000 noms, VYRON demandera un sous-dossier ; un fichier de plus de 64 Mo ne vient pas.

Les 5 000 fichiers du projet d'essai arrivent en 7 secondes, sans retard du réseau : chacun est mis sur le disque avant d'être dit arrivé.

## Les essais

`scripts/ssh-server.sh` lance le vrai `sshd` de l'ordinateur, pour lui seul, avec des clés faites sur place. Les réglages d'essai demandent exprès ce que VYRON doit refuser. La CI les joue sous Linux ; le faux serveur qui ment est essayé sur les trois systèmes.
