# VYRON : le serveur

*Un second programme, pour une équipe qui veut le sien (P6-01 à P6-06, 29/12/2026). Le code : `crates/vyron-server` ; ce que les deux se disent : `crates/vyron-collaboration`.*

VYRON n'a pas besoin de lui. Travailler seul, ou à plusieurs par Git, ne demande aucun serveur. Il sert à ce que Git ne porte pas : qui est là maintenant, et ce que l'équipe écrit au moment où elle l'écrit.

**En Rust**, comme le reste : il partage avec VYRON les mêmes types, mot pour mot. La fenêtre ne le contient jamais, un test y veille (`the_desktop_never_holds_a_server`).

## Le mettre en route

```sh
vyron-server init mon-serveur "La boutique"
vyron-server serve mon-serveur
```

`init` fait un dossier que vous seul lisez, avec `server.db` (tout ce qu'il garde) et `server.toml` (ses réglages), puis donne une invitation, pour vous. Il répond à cet ordinateur seul, sur `127.0.0.1:7447`.

**Pour une équipe**, il faut un certificat. Deux façons :

- un serveur qui en a déjà un devant lui, sur le même ordinateur (Caddy, nginx) : laissez `listen` tel quel, et écrivez `behind_a_server = true` ;
- le vôtre : `certificate`, `key`, et `listen = "0.0.0.0:7447"`.

Il refuse de démarrer s'il devait répondre à d'autres ordinateurs en clair : une session se volerait en chemin.

**Pour qu'il tourne tout seul** sous Linux, un fichier pour systemd est à côté du programme (`packaging/server/vyron-server.service`), avec les cinq commandes à lancer. Il n'y a droit qu'à son dossier.

| Commande | Ce qu'elle fait |
|---|---|
| `vyron-server invite DOSSIER` | une invitation pour quelqu'un qui s'en occupe aussi |
| `vyron-server people DOSSIER` | qui le serveur connaît |
| `vyron-server remove DOSSIER ID` | retire une personne et ses ordinateurs ; ce qu'elle a écrit reste |
| `vyron-server copy DOSSIER FICHIER` | copie tout ce qu'il garde, pendant qu'il tourne : votre sauvegarde |

## Qui est qui

Une personne n'a pas de mot de passe. Chacun de ses ordinateurs a une clé, faite pour ce serveur et gardée dans son trousseau ; le serveur n'en connaît que la moitié publique.

1. **Une invitation** fait entrer quelqu'un, une seule fois, pendant une semaine. Une autre, faite par la personne, ajoute un de ses ordinateurs.
2. **Une session** s'ouvre en signant ce que le serveur vient de tirer au hasard : une minute pour le faire, une seule fois. Ce qui est signé nomme le serveur et ne vaut rien ailleurs. Elle dure douze heures.
3. **Un ordinateur perdu** se retire : sa session et sa liaison s'arrêtent aussitôt.

Le serveur ne garde aucun secret, seulement leurs empreintes : qui copie `server.db` n'ouvre pas de session avec.

## Les droits

| Dans l'équipe | Lire | Écrire | Décider qui est là |
|---|---|---|---|
| Invité | oui | non | non |
| Membre | oui | oui | non |
| Propriétaire | oui | oui | oui |

Un espace peut être fermé, ou laissé en lecture, à une personne de l'équipe. Une équipe a toujours un propriétaire.

- Chaque droit est vérifié **dans la même transaction** que ce qu'il permet.
- Ce qu'une personne n'atteint pas **n'existe pas** pour elle : la réponse est la même que pour ce qui n'a jamais été.
- Un droit retiré l'est **aussitôt**, pour les liaisons déjà ouvertes aussi.
- Celui qui s'occupe du serveur ne voit pas les équipes des autres dans VYRON. Il a pourtant le fichier : le contenu n'y est pas chiffré.

## Ce qui se partage

Un **document** est un texte de deux mégaoctets au plus, et le serveur compte ses écritures : les notes, par exemple. On n'écrit que par-dessus ce que l'on a lu. Si quelqu'un a écrit entre-temps, le serveur refuse, la fenêtre relit, réunit les deux par [la règle de ce document](collaboration.md), et recommence. Le serveur ne fusionne rien lui-même.

Un **événement** dit ce qui s'est passé, avec un numéro qui grandit. Ils sont gardés quatre-vingt-dix jours.

## En direct

`/v1/live` est une liaison WebSocket. La fenêtre dit quels espaces elle suit et le dernier numéro entendu : ce qu'elle a manqué vient d'abord, puis ce qui arrive. Le serveur relit toujours ce qui est gardé : une coupure, une mise en veille ou un redémarrage ne perdent rien et ne répètent rien.

La **présence** n'est pas gardée. Elle dit qui est là et, si la personne le veut, quel fichier elle regarde ; sans nouvelle, elle s'efface en une minute.

## Les fichiers fabriqués

Ce que [les enchaînements d'un projet gardent](artifacts.md) peut aller sur le serveur : un installeur, un rapport, une bibliothèque. Une personne l'envoie, une autre le récupère ; rien ne part ni n'arrive tout seul.

- **Seul ce qui manque voyage.** Le serveur dit d'abord quels contenus il attend. Une version où un fichier sur dix a changé n'en envoie qu'un.
- **Un contenu est ce qu'il dit, ou n'est pas gardé.** Son empreinte est refaite à l'arrivée sur le serveur, puis à l'arrivée sur l'ordinateur.
- **Connaître une empreinte n'ouvre rien.** Un contenu ne se lit que dans un projet que la personne voit. Le serveur demande à une équipe un fichier qu'une autre a déjà, plutôt que de lui apprendre qu'il existe.
- **D'où ils viennent** les suit : le commit, les commandes, les outils. Les secrets d'une commande sont masqués avant l'envoi, et les fichiers privés ne sont pas nommés.
- **Rien ne s'efface seul.** `gigabytes_of_files`, dans `server.toml`, dit la place accordée : 20 au départ. Une fois pleine, le serveur refuse et le dit. Ce qui a été annoncé et n'est jamais venu est oublié après un jour.

Les contenus sont dans le dossier `files`, un sous-dossier par projet. `vyron-server copy` ne les prend pas : copiez ce dossier **après** la base. Dans l'autre ordre, la base nommerait des fichiers que la copie n'a pas.

## La console, dans un navigateur

`/console` montre à une équipe ce qu'elle partage, sur n'importe quel écran, celui d'un téléphone compris : les projets et qui y est, les notes et leurs réponses, les fichiers fabriqués, qui est dans l'équipe. On y répond, on règle une note, on invite, on change un rôle, on retire quelqu'un.

**Pour y entrer**, VYRON donne un code dans la fenêtre *Équipe* : dix lettres, bonnes une seule fois, pendant cinq minutes. La page vit alors avec l'ordinateur qui a donné le code : retiré, elle s'arrête aussi. Elle dure douze heures.

**Elle ne donne aucun droit** : ce sont ceux de la personne, vérifiés au même endroit que pour VYRON.

**Rien ne s'y exécute.** Le serveur fait des pages entières, sans un seul script, et le navigateur a l'ordre de n'en lancer aucun : une note qui contiendrait du code s'affiche comme du texte. Un autre site ne peut ni envoyer un formulaire à la place de la personne, ni enfermer la page dans la sienne.

La page ne se rafraîchit pas seule : une réponse que l'on écrit ne doit pas disparaître.

## Votre travail, de loin

Un agent qui attend un oui attend tout seul quand vous n'êtes pas devant l'ordinateur. La page *Votre travail* de la console montre ce qui tourne dans vos fenêtres de VYRON : agents, enchaînements, et la CI que vous suivez. On y lit ce qui est demandé et ce qui a changé, ligne par ligne ; on y refuse, on y arrête, et on y autorise une commande une fois.

- **Seulement si vous le voulez.** Une case, dans la fenêtre *Équipe*, éteinte au départ, sur chaque ordinateur.
- **Pour vous seul.** Les autres membres de l'équipe, propriétaires compris, n'y voient rien. Le serveur n'écrit rien de tout cela sur son disque, et l'oublie dès que VYRON se ferme.
- **Les secrets sont masqués** avant de partir, et aucune ligne d'un fichier privé ne part.
- **Le serveur transporte, VYRON décide.** Une réponse qui arrive doit porter sur la question qui attend encore, mot pour mot. Un oui venu de loin ne vaut que pour une commande montrée en entier et dont les fichiers ont leur copie, pour continuer au-delà d'une limite, et pour une étape qui ne déploie rien. Supprimer, lire un fichier privé, changer un fichier qui lance du code, se servir d'un outil, déployer : le oui se dit sur l'ordinateur. Un non et un arrêt sont toujours entendus.
- **Ce que cela suppose** : qui fait tourner le serveur pourrait répondre à votre place, dans ces limites. Ne cochez la case que sur un serveur en qui vous avez confiance.

**Être prévenu.** La personne qui s'occupe du serveur peut nommer, dans `notices`, des serveurs de notifications qui ont une application pour téléphone et prennent un texte par `POST`. Chacun donne alors dans la console une adresse à lui. Quand quelque chose l'attend ou se termine, il reçoit le nom du projet et ces mots, jamais la commande ni un nom de fichier. Vide, comme au départ, rien ne part nulle part.

## Les chemins

Tout est en JSON, sous `/v1` ; les types sont dans `crates/vyron-collaboration/src/wire.rs`. Un champ inconnu est ignoré, un mot inconnu mis de côté : un plus récent peut en dire plus. Un refus a toujours la même forme, `{"why": "missing"}`.

| Chemin | Ce qu'il fait |
|---|---|
| `GET /v1/hello` | qui est le serveur |
| `POST /v1/join`, `/v1/draw`, `/v1/session` ; `DELETE /v1/session` | entrer, puis ouvrir et fermer une session |
| `GET /v1/me`, `POST /v1/me/invitations`, `DELETE /v1/devices/{id}` | la personne et ses ordinateurs |
| `POST /v1/me/console` | un code pour entrer dans la console |
| `POST /v1/teams`, `GET /v1/teams/{id}` | les équipes |
| `POST /v1/teams/{id}/invitations`, `PUT` et `DELETE /v1/teams/{id}/people/{id}` | qui en est |
| `POST /v1/teams/{id}/workspaces`, `PUT /v1/workspaces/{id}/people/{id}` | les espaces, et qui y va |
| `GET` et `PUT /v1/workspaces/{id}/documents/{nom}` | les documents |
| `GET` et `POST /v1/workspaces/{id}/artifacts`, `DELETE …/artifacts/{id}` | les fichiers fabriqués |
| `GET` et `PUT /v1/workspaces/{id}/contents/{empreinte}` | ce qu'un fichier contient, tel quel |
| `GET /v1/workspaces/{id}/events?after=12` | ce qui s'est passé depuis |
| `GET /v1/live` | en direct |

Une même adresse peut frapper trente fois par minute pour entrer, et poser douze cents questions : au-delà, elle attend.

## Ce qui n'y est pas encore

Des exécuteurs pour les enchaînements (P6-07). La console ne montre pas encore les demandes de fusion : les sites qui les gardent ont leur page pour téléphone.
