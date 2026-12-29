# VYRON : le mur autour d'une commande

*P2-10 et P2-11 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-sandbox` (le mur), `crates/vyron-agent/src/behind.rs` (où l'agent le demande). Depuis P3-07, une étape d'un enchaînement peut le demander aussi : `crates/vyron-workflow/src/walled.rs`. Sous Linux et macOS ; Windows vient avec P2-12.*

## Pourquoi
Quand l'agent travaille dans une copie, votre projet est à l'abri. Le reste de votre ordinateur ne l'était pas : une commande est un programme ordinaire, qui lit ce que vous lisez. Le mur ferme cela. **C'est le noyau du système qui le tient, pas VYRON** : le programme placé derrière ne peut pas l'ôter, ni ceux qu'il lance.

## Quand il est là
Pour chaque commande et chaque test qu'une mission lance **dans une copie**. Il n'y a rien à installer ni à régler. La fiche de la mission dit s'il est là. Dans le projet, une commande de l'agent n'a pas de mur : elle travaille sur vos vrais fichiers, à votre demande.

**Une étape d'un enchaînement** l'a dès qu'elle dit où elle écrit, avec `writes`. Elle travaille dans le projet lui-même : elle le lit sauf ses fichiers privés, et n'écrit que dans ces dossiers. [Construire à l'abri](../platform/workflow-engine.md#construire-à-labri) dit le reste.

## Ce que voit la commande
| | Derrière le mur |
|---|---|
| Écrire | la copie, et deux dossiers vides à elle : son dossier personnel et ses fichiers temporaires, effacés avec la copie |
| Lire | la même chose, les programmes du système, et vos outils (Rust, Go, Node, Python, Java…) sans les clés rangées à côté |
| Vos fichiers, vos clés, les autres projets | non |
| Les autres programmes en cours, leurs variables | non |
| Internet, et les serveurs de votre ordinateur | non ; sous Linux, elle a un réseau à elle, où ses propres serveurs se parlent |
| L'agent SSH, le bureau, Docker, le trousseau | non |

## Internet, avec votre accord
Installer des paquets demande Internet. L'agent le demande alors pour cette commande, et la question le dit : *« avec Internet »*. Ce que vous acceptez une fois pour toutes sans Internet est redemandé avec. **Ce que contient la copie peut alors partir**, et la commande atteint aussi les serveurs qui tournent sur votre ordinateur ; vos fichiers et vos clés restent hors de sa portée. Si votre réseau a ses propres certificats, celui d'une entreprise par exemple, le fichier nommé par `SSL_CERT_FILE` ou une variable du même genre est lu lui aussi, à condition de ne contenir aucune clé.

## Ce que VYRON fait dans la copie
VYRON, lui, est hors du mur. Il ne lance donc pas Git dans une copie : une commande pourrait y avoir créé un dépôt dont les réglages choisissent un programme. Les résultats d'un test ne sont lus que si ce sont de vrais fichiers, pas des liens.

## Comment
VYRON se relance lui-même, avant toute fenêtre. Ce petit programme ferme les portes sur lui, puis devient la commande.

**Sous Linux**, en trois parties :
1. **Un système à part** (*namespaces*) : son réseau, sa mémoire partagée, et un disque où rien ne change hors de ses dossiers, pas même les droits ou la date d'un fichier.
2. **Les fichiers** (*Landlock*) : la liste de ce qu'il écrit et lit ; tout le reste est refusé. `/proc` n'est pas dans la liste, car on y lit les variables des autres programmes.
3. **Les appels au noyau** (*seccomp*) : pas de lien vers un programme du bureau, de clés du noyau, de mémoire d'un autre programme, ni de nouveau système à part.

**Sous macOS**, une seule, celle du système : *Seatbelt*, le bac à sable des applications de l'App Store, demandé par `/usr/bin/sandbox-exec`. Tout y est refusé, sauf une liste : les mêmes dossiers, le nom de la personne, l'heure, le nombre de processeurs. Le trousseau, le bureau, l'ouverture d'une autre application et les programmes que le système lancerait à sa place n'y sont pas. Vos fichiers ont un second nom sur un Mac, `/System/Volumes/Data` : il est fermé aussi.

Si une partie qui compte ne peut pas être posée, **la commande n'est pas lancée**.

## Ce que cela ne fait pas
- **Sous macOS, pas de réseau à elle** : le système n'en propose pas. Un test qui ouvre un serveur échoue sans Internet accordé.
- **Sous macOS, l'outil est ancien** : Apple le dit susceptible de changer, et n'offre rien d'autre à une application qui lance n'importe quel programme. S'il disparaît, la fiche de la mission le dit ; s'il ne comprend plus la liste, rien n'est lancé.
- **La taille et la date d'un fichier** dont elle connaît déjà le chemin se voient encore. Pas ce qu'il contient, ni ce que contient un dossier.
- **Un Linux d'avant 6.2** n'a pas ce mur. Les missions y marchent comme avant : chaque commande vous est demandée, et la fiche dit qu'elle peut agir hors de la copie.
- **Certaines distributions**, dont Ubuntu depuis 23.10, peuvent refuser le système à part. La commande n'a alors aucun réseau, même le sien : un test qui ouvre un serveur échoue sans Internet accordé. Elle peut aussi changer les droits et la date d'un fichier à vous dont elle devine le chemin, sans le lire ni l'écrire.
- **Quelques programmes s'y sentent à l'étroit** : `ps`, un terminal dans le terminal, ou un outil dont les réglages sont dans votre dossier personnel (Maven, Gradle).
- **La place et le temps du processeur** ne sont pas comptés : une commande peut remplir le disque. Elle a une durée maximale, et vous pouvez l'arrêter.
- **Une faille du noyau** ouvrirait le mur. Gardez votre système à jour.
- **Un agent externe** n'est pas derrière ce mur : il a besoin de votre compte chez son fournisseur.
- **Le niveau 4** s'appuie dessus : l'agent y lance ses commandes sans demander, sauf avec Internet ([les niveaux](../ai/autonomy-levels.md#le-niveau-4)).

## Ce qui empêche un retour en arrière
- `nothing_leaves_the_wall` : un programme hostile essaie de lire une clé, d'écrire hors de la copie, de joindre un serveur, de regarder un autre programme. Tout échoue.
- `what_it_starts_is_behind_it_too` et `a_wall_that_cannot_be_put_up_runs_nothing` : ni un enfant ni une panne n'ouvrent de passage.
- `a_test_does_its_work_behind_it` : un vrai travail y reste possible.
- `the_network_is_given_only_when_asked` et `the_network_is_asked_of_the_person` : Internet est une question à part.
- `its_commands_stay_in_the_copy` : la mission entière, avec un modèle qui essaie de sortir et un accord toujours donné.
- `git_does_not_follow_what_a_command_wrote` : un dépôt piégé dans la copie ne lance rien hors du mur.

- `a_build_reads_its_project_and_writes_where_it_may` et `a_trapped_build_reads_no_key_and_writes_only_in_its_place` : une construction piégée, dans le vrai dossier d'un projet.

La CI les lance sous Linux et sous macOS, et refuse d'avancer si l'un des deux n'a pas de mur : ces tests ne peuvent pas être sautés en silence.
