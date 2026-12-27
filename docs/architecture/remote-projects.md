# Un projet sur une autre machine

*Étude et choix de P1-11 de la [feuille de route 4.0](../feuille-de-route-4.0.md), commencés le 27/12/2026. Ses cinq séances sont écrites, puis deux de P1-12 : la recherche et le terminal. Pour s'en servir : [le guide](../guides/fr/another-computer.md). Ce qui reste de P1-12 : Git de là-bas.*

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

**Rien ne se lance ici dans cette copie**, même si vous faites confiance au dossier : ni Git, ni tâche, ni serveur de langage. Un terminal de cet ordinateur s'ouvre dans votre dossier personnel, pas dans la copie. Ce qui s'y lancerait tournerait sur votre ordinateur avec les fichiers d'un autre. L'explorateur le dit ; la recherche, les terminaux et Git travaillent là-bas, après votre accord.

## Tous les jours

| Ce que vous faites | Ce qui se passe |
|---|---|
| Créer un fichier | Il est écrit ici, puis envoyé. S'il y en a déjà un de ce nom là-bas, il ne le remplace pas |
| Renommer ou déplacer | C'est fait là-bas, puis ici, d'un seul mouvement ; les onglets suivent. Sans connexion, rien ne bouge et VYRON le dit |
| Supprimer | VYRON demande, avec le nombre de fichiers : il n'y a pas de corbeille là-bas. Ce qui en était venu ici va dans la corbeille de cet ordinateur |
| Rien | Toutes les 5 secondes, 30 si la fenêtre est derrière, les dossiers visibles et les fichiers ouverts sont regardés. Un texte que vous n'avez pas enregistré n'est jamais remplacé |
| Oublier une copie | Ses fichiers s'effacent d'ici, ses onglets se ferment. Refusé tant qu'une fenêtre l'a ouverte ; demandé une seconde fois si quelque chose n'est pas parti |

Un fichier changé là-bas depuis qu'il est ici n'est ni renommé ni supprimé : vous n'avez pas vu ce qu'il contient. Tant que la question est affichée, aucune nouvelle version n'arrive ; si l'une arrivait quand même, la suppression serait annulée. Un dossier n'est supprimé que de ce que VYRON y montre ; s'il cache autre chose, `.git` par exemple, il reste, et la fenêtre le dit.

Une copie qui n'est pas ouverte pendant 30 jours s'efface d'elle-même, sauf si quelque chose y attend d'être envoyé ou si un texte non enregistré en dépend.

**L'agent de VYRON n'y supprime rien** : ce qu'il efface ailleurs peut être repris, pas ici.

**Les limites.**

- Un changement qui garde la même taille, dans la même seconde, ne se voit pas : SFTP ne donne pas mieux.
- Un dossier vide de là-bas n'est pas montré ; un dossier vide créé ici y apparaît avec son premier fichier.
- Ne changer que les majuscules d'un nom, sur une machine qui les confond, est refusé comme un nom déjà pris.
- `ssh` sous Windows et macOS reste à essayer avec de vraies machines.

## Les commandes et la recherche

**Rien ne se lance là-bas avant votre accord**, demandé la première fois et gardé pour ce dossier précis, dans `state.toml`. Il se retire dans la fenêtre de la machine, et disparaît quand la copie est oubliée. L'agent ne s'en sert pas.

Les commandes ont leur propre connexion : un `sh` gardé ouvert, qui en lance une à la fois. Un dossier dont le compte n'a que SFTP reste donc utilisable, sans la recherche. Chaque mot part entre guillemets simples. Ce qu'un programme écrit revient entre des marques tirées au sort à chaque connexion ; le message d'accueil du serveur est ainsi ignoré, et rien de ce qu'un fichier contient ne peut passer pour une réponse. Une commande s'arrête quand vous le demandez, et n'est jamais rejouée.

**La recherche** cherche d'abord ici. *Chercher aussi sur…*, ou Entrée, demande à `find` et `grep` quels fichiers peuvent contenir ce texte ; ils viennent ici, et c'est le moteur de VYRON qui cherche dedans. Les résultats sont donc les mêmes que si tout était ici, majuscules, mots entiers et expressions régulières compris. Un fichier déjà ici mais changé là-bas est renouvelé, et un fichier que la liste ne connaissait pas y entre.

`grep` ne reçoit que le plus long morceau sûr : pour `total\s*=`, c'est `total`. Il peut en trouver trop, jamais trop peu. Quand rien n'est sûr, comme pour `\d+`, tous les fichiers sont à lire : ils viennent par 200, à votre demande.

**Les limites.** Les fichiers de plus de 4 Mo ne sont pas cherchés, comme ici. Le nombre apporté est limité à 200 par demande, mais pas leur taille totale. `find` et `grep` n'ont été essayés que sous Linux.

## Le terminal

Un terminal de ce projet est le `ssh` du système dans un onglet, avec le shell de votre compte là-bas, dans le dossier du projet. Il a sa propre connexion : une longue commande ne retient pas l'envoi des fichiers. Il demande le même accord que la recherche, et rien ne démarre avant.

Le nom du dossier part écrit en chiffres : aucun shell ne peut y lire une commande. Les questions de `ssh` viennent dans la fenêtre de la machine, jamais dans le terminal, où un programme de là-bas pourrait les imiter. Rien de ce que vous tapez ne part avant que votre shell soit là ; VYRON le sait par le titre que ce shell donne en premier. `~.` et `~C`, que `ssh` comprend dans un terminal, sont éteints : un texte collé ne coupe pas la connexion et n'y ouvre pas de passage.

Une ligne envoyée depuis un fichier va toujours sur la machine de ce fichier, quel que soit le terminal affiché. Un nom de fichier cliqué dans un terminal de là-bas ouvre celui du projet, jamais celui d'ici qui a le même nom. À la fermeture du projet, un terminal ouvert continue ; il ne redémarre pas sans son dossier. Ces terminaux ne reviennent pas au prochain lancement de VYRON.

## Git

La vue Git, les marges, les différences, l'historique et l'auteur d'une ligne demandent tout au Git de là-bas. Le dépôt n'est pas copié ici, et le Git d'ici n'est jamais lancé dans la copie. Il a sa propre connexion : ni une recherche ni un fichier qui arrive ne l'attendent.

**Il travaille avec les réglages du dépôt et de votre compte**, crochets compris, comme si vous l'aviez tapé dans un terminal de là-bas. C'est pourquoi il demande le même accord, avant même de lire l'état du dépôt. VYRON ne lui demande que ce qui est sur une liste : les lectures de ces vues, et ce que leurs boutons font. Tout le reste est refusé. Un autre outil de VYRON qui chercherait un dépôt dans ce dossier n'en trouve pas.

| Quand | Ce qui se passe |
|---|---|
| Vous enregistrez puis validez aussitôt | Git attend que ce qui a été enregistré soit arrivé là-bas |
| Un fichier attend votre réponse | Rien ne se fait, et VYRON dit lequel : Git ne verrait pas votre texte |
| Vous changez de branche | Les fichiers changés là-bas reviennent ici, ceux qui n'y sont plus disparaissent. Un texte non enregistré n'est jamais remplacé |
| La connexion tombe | Ce qui était affiché reste. Une action qui attendait est abandonnée, et VYRON le dit : elle n'est jamais refaite dans votre dos |
| Vous retirez votre accord | Ce qui tourne s'arrête, et tout ce que Git avait dit disparaît de la fenêtre |

L'état est relu toutes les quatre secondes, moins souvent quand la réponse est longue à venir.

**Les limites.** Le dépôt doit commencer dans le dossier ouvert. Réorganiser les commits, les espaces de travail parallèles et les outils d'IA qui lisent les changements ne s'en servent pas encore. Un mot de passe que Git demanderait pour envoyer ou recevoir ne peut pas être tapé dans la fenêtre : faites-le dans un terminal de là-bas.

## Les essais

`scripts/ssh-server.sh` lance le vrai `sshd` de l'ordinateur, pour lui seul, avec des clés faites sur place. Les réglages d'essai demandent exprès ce que VYRON doit refuser. Un envoi de 40 Mo y est coupé en route, puis repris. Vingt-huit parcours suivent la fenêtre entière, avec une connexion que l'essai coupe et rétablit. La CI les joue sous Linux ; le faux serveur qui ment est essayé sur les trois systèmes.
