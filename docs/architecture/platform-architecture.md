# VYRON — l'architecture de la plateforme

*Ce qui existe dans le code, brique par brique. L'ambition et l'ordre des phases sont dans [la vision](vision-plateforme.md) ; les couches, dans [l'architecture cible](../architecture-cible.md).*

## 1. L'identité d'un projet (P1-02, 24/12/2026)
VYRON garde des choses sur chaque projet : sa courbe de santé, ses tests passés, le dernier contrôle de ses dépendances, l'index de la recherche par le sens. Tout cela porte le nom d'une **identité**, `ProjectId`, et non plus celui du chemin du dossier. Un projet renommé ou déplacé retrouve tout ; deux copies ne se mélangent pas.

- `ProjectId` vit dans `vyron-platform-core` : 128 bits, écrits en 32 chiffres hexadécimaux.
- La règle et le registre vivent dans `vyron_filesystem::projects`.
- La fenêtre s'en sert par `Host::project` et `crates/vyron-ui/src/identity.rs`.

### Elle ne donne aucun droit
La confiance se demande et se garde **par le chemin**, comme avant : un dossier déplacé, copié ou renommé la redemande. Aucune fonction de confiance ne reçoit de `ProjectId`.

Rien n'est écrit dans le projet, et rien de ce qu'on y lit ne lui donne une identité : un projet peut être hostile. Ses commits peuvent seulement éviter une question à la personne.

### Comment un projet est reconnu
| Ce que VYRON voit | Ce qu'il en fait |
|---|---|
| le même dossier pour le disque (numéro et date de création), l'ancien endroit est vide | c'est le même projet, déplacé |
| ce même dossier, mais l'ancien existe toujours sur un autre disque | un disque copié : un nouveau projet |
| le même chemin, avec une autre date de création | un dossier mis à la place d'un autre : un nouveau projet |
| sous macOS, le même chemin et le même numéro, avec une date plus ancienne | le même projet : une synchronisation peut y reculer cette date |
| le même chemin, et un disque qui ne donne pas de date | le chemin décide, comme avant |
| un projet en ligne | l'identité vient du serveur, du dépôt et de la branche, où que soit la copie |
| autre chose | un nouveau projet |

Sous Windows, le numéro du dossier ne se lit pas sans une dépendance de plus : la date de création sert seule, si elle est précise. Deux projets possibles : aucun n'est choisi. Deux copies faites par un outil qui garde cette date ont donc la même marque : si elles échangent leurs noms, le chemin décide, comme avant.

**Les dossiers créés au même instant** (`projects/twins.rs`). L'horloge du disque de Windows n'avance que toutes les 15 millisecondes environ : un clone, une archive ouverte ou un projet neuf font plusieurs dossiers de même date. Le registre note donc ceux qui sont autour du projet, au-dessus, à côté et dedans. Un dossier trouvé ailleurs n'est le projet que si :

- ce n'est pas l'un d'eux ;
- chacun de ceux du dehors est retrouvé, à sa place ou déplacé avec le projet, et il en reste un de ceux du dedans ;
- il n'a pas autour de lui un autre dossier de cette date que VYRON ne connaissait pas ;
- quelque chose est arrivé dans le dossier où il est depuis que le projet a été vu.

Sinon VYRON ne choisit pas : c'est un nouveau projet, et la question ci-dessous peut être posée même si le nom a changé (sauf pour l'un d'eux, qui n'est pas le projet). Reste une limite : deux dossiers du même instant dont l'un prend le nom de l'autre, disparu. Le chemin décide, comme avant.

Windows rend aussi, pendant quelques secondes, sa date à un *fichier* refait sous le même nom. Il ne le fait pas pour un dossier (MS-FSA, 2.1.5.1.1) : un projet refait à la place d'un autre a bien une autre date.

**Sous une fenêtre ouverte.** Un autre dossier peut prendre la place du projet sans que VYRON l'ouvre de nouveau. Avant de garder ou de relire quelque chose, la fenêtre regarde donc encore quel projet est là, sur un fil de fond (`Workbench::identity_now`, `Host::project_now`). Un projet que le registre n'a pas pu noter à l'ouverture est cherché de nouveau au même moment.

**La question.** Un projet effacé puis cloné de nouveau a une autre marque. VYRON demande alors si c'est le projet d'avant, en montrant l'ancien chemin. Il ne le demande que si le dossier est approuvé, que l'ancien n'est plus là et qu'il avait une courbe ou des tests. Au même endroit, cela suffit : un clone sans son histoire n'a aucun commit connu. Ailleurs, il faut aussi le même nom de dossier (ou la même date, voir plus haut) et un commit connu de l'ancien ; s'il manque, VYRON regarde encore aux ouvertures suivantes. Oui : ce que l'ancien avait est copié et joint ; si l'ancien attendait lui-même une réponse, la question suivante est la sienne. Non : plus rien n'est demandé.

### Le registre
`projects.json`, à côté de `state.toml`, suit les règles des fichiers que VYRON garde : un numéro, ce qu'il ne connaît pas gardé, une version plus récente jamais touchée, deux exemplaires à jour, un verrou entre les fenêtres. Il dit, pour chaque projet, son identité, son dossier, la marque du disque et les endroits d'avant.

S'il est illisible, avec son double, il est mis de côté, la personne le lit dans le bandeau et chaque projet repart à neuf. S'il ne peut pas être écrit, un projet connu marche encore ; un nouveau n'est pas gardé cette fois.

### Les fichiers d'avant
Un ancien VYRON nommait ces fichiers d'après le chemin. Ils sont **copiés** sous l'identité la première fois, relus et comparés ; l'ancien reste. Arrêtée à n'importe quel moment, la reprise recommence sans rien perdre ni doubler. Ce qu'un ancien VYRON y ajoute ensuite est joint au retour, tant que le projet n'a pas bougé. S'il a bougé, ce qu'un ancien VYRON a gardé au nouvel endroit n'est pas repris : rien n'y dit si c'est de ce projet ou d'un autre qui était là. Ces fichiers restent où ils sont.

Une branche publiée part d'une copie de ce qu'avait la branche quittée. L'index de la recherche par le sens est lourd et se refait : seules les cinq branches en ligne ouvertes en dernier gardent le leur.

Code Timeline ne déplace rien : il lit aussi les versions gardées aux endroits d'avant, pour la période où ce projet y était. Cette période finit au moment du déplacement quand le disque le dit (Linux, macOS), ou quand le dossier qui a pris la place a été créé. Une version qui peut être de deux projets n'est montrée dans aucun : proposer le texte d'un autre serait pire. Sur une branche publiée, les versions de la branche quittée restent montrées : ce sont les mêmes fichiers.

### Ce qui reste nommé par le chemin
La confiance (elle doit le rester), les onglets et la session, les arguments du débogueur, le journal, les copies de ce que l'agent change, l'historique local de chaque fichier. Un point suivant peut les faire suivre un par un, sauf la confiance.

### Garder une chose de plus par projet
La nommer avec `Project::file`, dès le premier jour. Elle n'a rien à reprendre d'un chemin : la liste de `projects/keep.rs` ne contient que les quatre sortes d'avant.

## 2. Ce qui arrive au projet (P1-03, 24/12/2026)
Trois événements : le projet est fermé, un projet est ouvert, le dossier est approuvé. `vyron-event-bus` les dit à tous ceux de la liste `LISTENERS` (`crates/vyron-ui/src/heard.rs`), sur le fil de la fenêtre, dans l'ordre. Chacun porte le dossier et l'identité du projet, si elle est déjà connue. Ils disent un fait et ne donnent aucun droit. Chaque outil y répond par `Tool::leave` : ce qu'il faisait pour un projet ne finit pas dans un autre. Les règles : [les événements](event-system.md).

## 3. Un fichier a changé (P1-04, 26/12/2026)
Un quatrième événement, `FilesChanged`, porte les `Changes` de `vyron-platform-core` : qui a écrit, quels fichiers, et les dossiers où quelque chose a pu changer. On écrit dans un projet par une seule porte, `vyron_filesystem::Door`, qui vérifie la place, garde les versions et rend ce qu'elle a fait. Un test lit les sources et refuse une écriture hors de la porte : plus personne n'en est dispensé. Les serveurs de langage, l'explorateur, Git, la recherche et les fenêtres des outils l'apprennent par cet événement. Le détail : [les événements](event-system.md).

## 4. Quel document, et quel texte (P1-05, 26/12/2026)
Une réponse vaut pour le document **et** pour le texte sur lesquels elle a été préparée. Ces deux numéros ont chacun leur type : les inverser ne compile pas.

- `DocumentId`, dans `vyron-platform-core` : quel document ouvert, dans cette fenêtre. Seul `Workbench::new_id` en donne ; il n'est jamais écrit sur le disque.
- `TextVersion`, dans `vyron-editor` : quel texte a ce document. Annuler rend une version d'avant : deux versions sont égales ou non, aucune ne vient « avant » l'autre.
- `DocumentAt`, dans `vyron-filesystem` : les deux ensemble. `Workbench::still` rend le document s'il en est encore là.
- `TextsRead`, pour un serveur de langage : tous les textes qu'il avait quand on l'a interrogé.

Ce qui arrive en retard ne s'écrit nulle part, et une phrase le dit. Le test `documents_and_versions.rs` de `vyron-core` lit les sources et refuse un nouveau numéro sans type.

## 5. Ce qui tourne en même temps (P1-06, 26/12/2026)

`Runs`, dans `vyron-core` (`process/runs.rs`), tient la liste de ce qui tourne dans les projets. La fenêtre en a une seule, et la prête aux outils (`Host::runs`) et à l'agent. Ce que vous lancez y entre tout de suite (`enter`) ; une commande de l'agent attend son tour (`in_turn`) tant que quelque chose tourne dans le même dossier, dans un dossier au-dessus ou au-dessous. La place se rend toute seule quand le travail finit, même par une erreur.

L'agent demande d'abord votre accord, attend ensuite, et ne copie les fichiers à protéger qu'après l'attente : ils ont pu changer. Il attend cinq minutes au plus, puis part quand même ; le modèle apprend combien de temps il a attendu et pour qui. Une mesure sait ce qui a tourné à côté d'elle (`Place::beside`).

Quand un outil finit, il le dit par `Host::run_over` : tout le dossier est annoncé comme changé (partie 3), et la barre d'état dit la fin, avec le nom du projet si un autre est affiché. Un arrêt demandé ne dit rien : vous le savez. Une commande ne se lance que par `process::run` ; le test `one_way_to_run.rs` de `vyron-core` le vérifie, et nomme les programmes avec lesquels on dialogue (débogueurs, serveurs de langage).

Limites : un terminal, une tâche, un agent externe et une autre fenêtre de VYRON ne sont pas dans la liste. Elle ne range pas les travaux par importance ; c'est le planificateur de P3-02.

## 6. Une seule règle pour les permissions

`permission`, dans `vyron-platform-core`, dit ce qu'un agent ou un outil peut faire dans un projet. On lui donne qui agit, ce qu'il veut (lire, écrire, supprimer, lancer, envoyer à un modèle, aller sur le réseau) et les faits : où est le fichier, s'il est protégé, privé, s'il lance du code, si une copie en est gardée. Elle répond « permis », « à demander » ou « refusé », avec la raison. Elle ne lit ni le disque ni les réglages.

Quatre lois sont vérifiées sur toutes les demandes possibles : votre accord ne lève jamais un refus ; un accord ne vaut que pour la question posée ; un fait plus grave ne rend jamais la réponse plus souple ; rien ne se lance dans un dossier auquel vous ne faites pas confiance.

L'agent de VYRON la consulte avant de vous poser une question, et la porte des fichiers la consulte de nouveau juste avant d'écrire. La place d'un fichier (hors du projet, dans Git) reste vérifiée par la porte elle-même : elle refuse même si la règle est mal consultée. Un tableau de cas, `crates/vyron-platform-core/tests/cases`, dit chaque réponse ; les tests de la règle, de la porte, de l'agent de VYRON, d'un agent externe et de la fenêtre le jouent, chacun pour ce qui le concerne. Un agent externe demande parfois plus que la règle ne l'exige, par exemple avant de supprimer un fichier dans sa copie.

La fenêtre la consulte aussi : avant de lancer un outil dans un dossier, avant d'envoyer un fichier privé à un modèle, avant une requête HTTP qui emporte une variable du système. La question et le souvenir de votre réponse restent là où vous les voyez.

Deux tests empêchent un retour en arrière. `crates/vyron-core/tests/one_rule_for_permissions.rs` lit le code : une fonction qui regarde si un fichier est privé, protégé ou lance du code interroge la règle, ou figure dans une courte liste avec sa raison. Un autre essaie chaque outil donné à l'agent sur un fichier privé : aucun n'en montre une ligne sans votre accord, et un outil nouveau, absent de cet essai, le fait échouer. Ils trouvent un oubli, pas une vérification écrite avec d'autres mots.

À part : une extension garde ses quatre permissions, que vous lui donnez à l'installation, et la publication d'un projet en ligne vous montre chaque fichier à cocher.

## 7. Ce que `vyron-platform-core` ne contient pas encore
Les autres identités de la vision (`WorkspaceId`, `AgentId`…) et les capacités. Chacune y entre avec la première partie du code qui s'en sert, jamais d'avance.
