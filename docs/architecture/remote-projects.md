# Un projet sur une autre machine

*Étude et choix de P1-11 de la [feuille de route 4.0](../feuille-de-route-4.0.md), commencés le 27/12/2026. Ce qui est écrit : la connexion, l'échange des fichiers, la copie d'ici, l'enregistrement et la fenêtre. Ce qui vient : l'usage de tous les jours.*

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
| `ask` | Apporte à la fenêtre les questions de `ssh` : l'empreinte, un mot de passe, une phrase |
| `settings` | Trouve les noms de machines dans vos réglages de `ssh`, pour les proposer |
| `wire` | Parle SFTP, version 3 : lister, lire, écrire, renommer, enlever |
| `mirror` | Garde ici la liste du dossier et les fichiers ouverts, et envoie ce que vous changez |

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
| `copy.json` | La machine et le dossier ; pour chaque fichier arrivé : sa taille, sa date et ses droits là-bas, et l'empreinte de son contenu ; les fichiers qui attendent d'être envoyés |
| `list.json` | Les fichiers de là-bas à la dernière lecture, et ceux qui ne peuvent pas s'ouvrir ici |

- **Ce que vous avez changé ici n'est jamais remplacé.** L'empreinte le dit, même si VYRON s'est arrêté au milieu.
- **Un nom que votre système ne sait pas écrire est montré, sans s'ouvrir** : `a:b` sous Windows, deux noms qui ne diffèrent que par une majuscule sur un disque qui les confond.
- **Un lien est lu comme le fichier où il mène**, s'il reste dans le dossier. Aucun lien n'est créé ici.
- **Un fichier en train d'être écrit là-bas** est relu, trois fois au plus ; il n'est jamais gardé à moitié.
- Les dossiers cachés par vos réglages ne sont pas lus, ni `.git`. Au-delà de 100 000 noms, VYRON demandera un sous-dossier ; un fichier de plus de 64 Mo ne vient pas.

Les 5 000 fichiers du projet d'essai arrivent en 7 secondes, sans retard du réseau : chacun est mis sur le disque avant d'être dit arrivé.

## Enregistrer

1. Le fichier est d'abord enregistré ici, comme n'importe quel autre, et noté comme en attente.
2. Celui de là-bas est relu et comparé avec ce qui en était venu. S'il a changé, s'il a disparu ou s'il est en lecture seule, rien n'est écrit : c'est à vous de choisir.
3. Le nouveau texte est écrit à côté, sous un nom provisoire que la copie connaît, avec les droits de l'ancien.
4. L'ancien est regardé une dernière fois, puis remplacé d'un coup.
5. Le fichier n'attend plus.

Si la connexion tombe à l'une de ces étapes, il y a là-bas l'ancien texte ou le nouveau, jamais un morceau. Au retour, le fichier provisoire est enlevé et l'envoi recommence, sans rien vous demander. Un enregistrement que VYRON n'aurait pas eu le temps de noter est retrouvé à l'ouverture suivante.

| Ce qui demande votre accord | Pourquoi |
|---|---|
| Remplacer un fichier changé ou supprimé là-bas | L'accord vaut pour la version que vous avez vue, pas pour la suivante |
| Écrire directement dans le fichier | Le dossier ne permet pas d'écrire à côté : une coupure laisserait un morceau, jusqu'au prochain envoi |
| Suivre un lien qui sort du dossier | Le fichier est ailleurs que dans ce que vous avez ouvert |

**Deux limites.** SFTP ne sait pas dire « remplace-le seulement s'il n'a pas changé » : entre le dernier regard et le remplacement, il reste le temps d'une réponse. Et le propriétaire d'un fichier, ses autres noms (liens durs) et ses droits étendus peuvent changer, comme avec tout éditeur qui remplace un fichier.

## La fenêtre

*Fichier › Ouvrir un dossier sur une autre machine (SSH)…* demande l'adresse, ou propose les machines de vos réglages et les dossiers déjà ouverts.

| Quand | Ce que fait la fenêtre |
|---|---|
| Machine jamais vue | Elle montre son empreinte ; *Annuler* est choisi d'avance |
| Mot de passe ou phrase | Elle montre la question de `ssh`, mot pour mot. La réponse reste en mémoire jusqu'à la fermeture, pour se reconnecter seule ; elle n'est jamais écrite |
| Vous ouvrez un fichier | Il vient, puis s'ouvre. Hors connexion, il s'ouvrira au retour |
| Vous enregistrez | *Enregistré ici, envoi…*, puis *Enregistré sur atelier* une fois qu'il y est |
| La connexion tombe | Elle réessaie seule après 1, 2, 5, 15, puis 30 secondes. Vous continuez à écrire |
| Le fichier a changé là-bas | Elle demande : comparer, garder le vôtre ou prendre l'autre |
| Vous fermez VYRON | Elle attend les envois, dix secondes au plus. S'il reste des fichiers, elle le dit ; ils partiront à la prochaine ouverture |

`ssh` pose ses questions en lançant VYRON lui-même, qui les passe à la fenêtre avec un jeton à usage unique : la réponse n'est ni dans une commande, ni dans une variable.

**Rien ne se lance ici dans cette copie**, même si vous faites confiance au dossier : ni Git, ni tâche, ni terminal, ni serveur de langage. Ce qui s'y lancerait tournerait sur votre ordinateur avec les fichiers d'un autre. L'explorateur le dit, et les commandes et Git de là-bas viennent avec P1-12.

**Pas encore possible** : créer, renommer ou supprimer là-bas ; voir seul ce qui y change ; oublier une copie. C'est la cinquième séance. Et `ssh` sous Windows et macOS reste à essayer avec de vraies machines.

## Les essais

`scripts/ssh-server.sh` lance le vrai `sshd` de l'ordinateur, pour lui seul, avec des clés faites sur place. Les réglages d'essai demandent exprès ce que VYRON doit refuser. Un envoi de 40 Mo y est coupé en route, puis repris. Dix parcours suivent la fenêtre entière, avec une connexion que l'essai coupe et rétablit. La CI les joue sous Linux ; le faux serveur qui ment est essayé sur les trois systèmes.
