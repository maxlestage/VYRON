# VYRON — les événements de la plateforme

*P1-03 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 24/12/2026. Le code : `crates/vyron-event-bus` (l'envoi) et `crates/vyron-ui/src/heard.rs` (la liste de ceux qui écoutent).*

## Ce que cela change
Le projet d'une fenêtre change : on en ouvre un autre, on le ferme, on l'approuve. Avant, chaque partie s'en apercevait seule, souvent quand sa fenêtre se dessinait. Un outil fermé, ou au milieu d'une tâche, gardait donc quelque chose du projet quitté et le montrait, ou l'écrivait, dans le suivant. Maintenant, chacune l'apprend au moment où cela arrive.

## Les événements du projet
| Événement | Quand | Ce que la fenêtre montre alors |
|---|---|---|
| `ProjectClosed` | juste avant de quitter un projet, une seule fois | encore le projet quitté, et sa confiance |
| `ProjectOpened` | le projet est là, sa confiance connue, ses réglages lus | le nouveau projet |
| `FolderTrusted` | la personne vient d'approuver le dossier ouvert | le même projet, où Git peut maintenant travailler |

Chacun porte le dossier et, si elle est déjà connue, [l'identité du projet](platform-architecture.md) : personne ne l'attend. Rouvrir le même dossier ne dit rien. Aller d'un espace de travail à un autre dit les deux, comme tout autre changement.

## Les règles
- **Un événement ne donne aucun droit.** Qui veut lancer quelque chose demande la confiance là où elle est gardée, même après `FolderTrusted`.
- **Ce qui protège la personne ne dépend pas de la liste** : `open_folder` et `close_folder` l'appellent par son nom (la confiance, les copies en ligne, les agents).
- **Aucun ordre entre ceux qui écoutent.** Un test les appelle dans l'autre sens et compare.
- **Un auditeur qui échoue n'arrête pas les autres.** Le journal de VYRON garde son nom, et celui de qui tient la fenêtre plus de 8 ms.
- **Un auditeur ne change pas le projet de la fenêtre** : `open_folder` et `close_folder` refusent pendant qu'un événement est dit, et le journal le note. Sinon les uns finiraient dans un projet et les autres dans un autre.
- **Un auditeur n'écrit aucun fichier du projet** : il dirait des fichiers pendant qu'on en dit. Ce serait dit après, compté et noté dans le journal ; un test vérifie qu'aucune façon d'écrire ne le fait.
- **Un auditeur ne lit rien** : il oublie, arrête, et note ce qui est à relire. Les outils restés ouverts sont relus aux images suivantes, **un par image** (`heard_poll`) : la fenêtre n'attend jamais la somme de leurs lectures. Quand rien n'attend, une image ne fait rien de plus.

## Ce que fait un outil
Chaque outil qui a sa fenêtre écrit `Tool::leave` : il arrête ce qu'il faisait pour le projet et oublie ce qu'il en tenait. La fonction est obligatoire : le compilateur la réclame à un nouvel outil. Un outil sans lien avec un projet le dit dans une fonction vide.

- Ce qui était fini est pris avant ; ce qui ne peut pas s'arrêter au milieu (compacter un dépôt, envoyer des commits, remplacer dans tous les fichiers, créer un espace de travail) va au bout et parle en nommant son projet.
- Ce qui est arrêté est dit, avec le nom du projet : la commande observée, une compilation, des tests, une vérification en ligne (`Tool::at_work`). Observatory le redit au retour dans le projet ; Test Radar y garde les tests arrêtés. Une mesure en cours fait exception : elle [continue pendant la visite](runs.md#un-court-passage-dans-un-autre-projet), et l'outil la nomme (`Tool::away`).
- Ce que la personne écrivait l'attend dans son projet, jusqu'à la fermeture de VYRON : le message du prochain commit et « Modifier la dernière validation », la note du journal, une entrée de la mémoire du projet, l'étape d'une visite guidée, la mécanique d'un jeu, la commande à observer ou à tester. Une note écrite sans projet ouvert n'est jamais perdue non plus. Les recherches et les filtres s'effacent.
- L'environnement choisi pour les requêtes HTTP reste celui du fichier qui le nomme : il ne passe pas à un autre projet, et ne revient pas seul au premier de la liste.
- Un fichier choisi ailleurs que dans le projet, une base de données ouverte et les terminaux restent.
- Un outil dont la fenêtre est ouverte lit le projet suivant. Il ne prend pas pour cela le fichier d'un onglet resté ouvert de l'ancien : seule la personne le lui demande. À l'approbation, seuls ceux qui lisent Git relisent.
- Dans un projet en ligne, un outil qui lit l'historique attend de savoir s'il est là. S'il manque, l'outil se ferme et dit pourquoi, sans ouvrir d'autre fenêtre.

Les domaines (`crates/vyron-ui/src/domains`) ont chacun **une** liste de leurs outils, qui sert à les faire avancer, à les dessiner et à les prévenir : un outil ajouté là n'est oublié nulle part.

## Un fichier a changé (P1-04, 26/12/2026)
Un quatrième événement, `FilesChanged`, dit ce qui a été écrit. Avant, chaque écrivain tenait sa propre liste de ce qu'il fallait relire, et en oubliait : un fichier créé n'était pas dans l'explorateur, Git attendait quelques secondes, Code Timeline ne connaissait pas les textes de l'agent.

### Une seule porte pour écrire
`vyron_filesystem::Door` écrit dans un projet. Elle vérifie que rien n'en sort (ni par un lien, ni dans `.git`), écrit le fichier entier ou pas du tout, garde ses versions dans l'historique local, et note ce qu'elle a fait. `close()` rend ces `Changes` : qui a écrit (la personne, l'agent, un outil, Git), quels fichiers (créé, écrit, supprimé, déplacé), et les dossiers où l'on sait seulement que quelque chose a pu changer (`under` : une commande de l'agent, un pull).

| Qui | Comment |
|---|---|
| un outil, pour un fichier | `host.write(racine, chemin, octets)` : une ligne |
| un outil, pour plusieurs | `host.door(racine)`, écrire, puis `host.changed(porte.close())` |
| un outil, pour des dizaines ou des milliers | `Rewriting` (`vyron-tools`), sur un fil : les fichiers ouverts avec des changements sont laissés, le reste est annoncé et dit une fois à la fin |
| un serveur de langage | `lsp_change` (`crates/vyron-ui/src/lsp/writing.rs`) : les documents ouverts tout de suite, les autres fichiers sur un fil |
| un outil qui ajoute à un fichier | `rewrite_file` (`vyron-tools`) : encodage gardé, et chaque ligne qui n'a pas changé finit comme avant, même si le fichier mélange les deux fins de ligne ; un fichier illisible, ou ouvert avec des changements, est refusé et laissé tel quel |
| la fenêtre, un moteur | `Door::of_project`, et ses `Changes` vont à `files_changed` |
| la personne, là où elle l'a choisi (explorateur, Enregistrer sous) | `Door::of_person`, jamais pour un texte venu d'un modèle ; la liste de ceux qui l'ouvrent est courte et donne leur raison |

Une porte qui s'arrête sur une erreur rend quand même ce qu'elle avait fait. Si le code oublie de la fermer, un test s'arrête dessus et le journal le note. Un travail perdu en route est dit par `under` : on relit, plutôt que de montrer un ancien texte.

**Un fichier protégé contre l'écriture n'est jamais remplacé par un outil** : la porte le refuse, l'outil dit son nom, et les autres fichiers sont faits. Protégé sur le disque, ou nommé par un motif du réglage `files.read_only` (`with_read_only`) : c'est pareil, que le fichier soit ouvert ou non. L'agent, lui, le remplace encore, comme avant P1-04 : c'est aussi une question posée au propriétaire. La porte rend aussi la date du fichier telle qu'elle l'a mise en place (`stamp`), prise avant : ce qu'un autre programme écrit juste après n'est pas pris pour le texte de VYRON.

Ce qui est dit, c'est la place d'un fichier sur le disque. Seule exception, un lien que l'on déplace, copie ou supprime : c'est lui qui est dit, pas ce qu'il montre (`paths::itself`).

### Quand il y a beaucoup de fichiers
Renommer un symbole peut toucher des milliers de fichiers. Avec l'attente du disque après chacun, ce serait des minutes : une porte `in_batch` n'attend pas, et chaque fichier reste entier ou inchangé. Mesuré le 26/12/2026 (Linux, sans optimisation, fichiers de 4,5 Ko, versions gardées) : 100 fichiers en 36 ms, 1 000 en 0,4 s, 3 000 en 1,6 s. C'est trop pour la fenêtre dès 300 fichiers : ces écritures sont donc sur un fil, et elle n'est tenue que 13 ms au plus pour 3 000 fichiers.

N'attendent pas le disque : les serveurs de langage, les liens des notes, Unicode Guard et Color Studio (la liste `IN_BATCH` de `one_door_to_write.rs`). « Remplacer dans le projet » l'attend après chaque fichier, comme avant : il était déjà sur un fil, et une coupure de courant ne vide aucun fichier.

- **Un travail à la fois** pour les serveurs de langage, et un à la fois pour les liens des notes : deux peuvent toucher les mêmes fichiers, et chacun part de ce que le précédent a laissé. Un fichier que l'on renomme attend que ce qui le nomme soit écrit. Unicode Guard et Color Studio grisent leurs boutons pendant qu'ils écrivent.
- **Un fichier enregistré entre-temps est laissé, et nommé** : ce que donne un serveur de langage est une place dans le texte d'avant. L'état du fichier est noté quand la réponse arrive (`Stamp`), et comparé juste avant d'écrire.
- **Un projet en ligne n'est ni retiré ni mis à jour** tant qu'on y écrit (`Writes::begin_in`), même quitté, même depuis une autre fenêtre.
- **Un projet quitté reçoit tout** : la moitié d'un nouveau nom serait pire. La phrase finale nomme alors le projet.
- **Un travail perdu en route** est dit par `under` ; le serveur entend que ce n'est pas fait, et le fichier garde son nom.
- **VYRON attend, au plus 10 secondes, avant de se fermer** (`Writes`, `wait_for_writes`).

Une seule phrase dit ce qui est fait et le premier fichier laissé, avec sa raison et le nombre des autres (`say_written`).

### Ce que garde Code Timeline
Un enregistrement de la personne garde le nouveau texte. Pour l'agent et les outils, le texte d'avant est gardé aussi, et chaque version dit de qui elle vient. **Un fichier privé** (`.env`, `prod.env`, `.envrc`, une clé, ou un lien vers l'un d'eux) n'y entre pas par la porte, sauf quand la personne l'enregistre elle-même. Accepter une proposition sur un `.env` garde encore l'ancien contenu, comme avant : c'est une question posée au propriétaire.

### Ce que chacun en fait
| Qui écoute | Ce qu'il fait |
|---|---|
| documents | relit le document ouvert sans changement ; pour un document modifié, prévient et ne touche à rien, sauf si le fichier contient toujours le texte sur lequel la personne écrit : il n'y a alors rien à dire. Relit aussi l'image affichée, et l'indentation des fichiers situés sous un `.editorconfig` écrit ou ramené par Git, si ce qu'il dit pour eux a changé |
| explorateur | relit les dossiers où quelque chose est apparu ou parti, aussi quand ils sont ouverts par un lien ; tout, si l'on ne sait pas quoi |
| Git | relit son état |
| réglages | les relit si l'un de leurs fichiers est nommé, ou a vraiment changé |
| aperçu | recharge une fois ce qui est servi |
| Code Timeline | relit les versions du fichier montré |
| outils (Data Viewer, Hex View) | relisent le fichier montré, et gardent la place |
| projet | la liste de « Aller au fichier » est refaite si un fichier est né ou parti ; une recherche affichée est refaite, sauf après un simple enregistrement : celle qui est en cours finit d'abord, et la question « Remplacer ? » reste affichée |
| serveurs de langage | reçoivent `workspace/didChangeWatchedFiles` pour les fichiers de leur dossier, par messages de 500 au plus. Après un pull, on ne sait pas quels fichiers : ils n'entendent rien |
| liens | les liens des notes ouvertes sont vérifiés de nouveau |
| Neovim | regarde si son fichier a changé ; c'est lui qui demande, si la personne y a écrit |

Un auditeur ne fait que noter ; la lecture vient juste après, quand tous ont entendu. Un outil dépose ce qu'il a écrit et la fenêtre le dit à la fin de l'image : sa propre phrase n'est pas effacée. Une action Git qui ne touche aucun fichier (indexer, récupérer) n'annonce rien.

### Le test qui empêche de revenir en arrière
`crates/vyron-core/tests/one_door_to_write.rs` lit les sources : une écriture hors de la porte fait échouer la CI, avec la marche à suivre. Ses listes : `KNOWN` (ce qui n'écrit que dans les dossiers de VYRON, avec sa raison), `OF_PERSON`, et `WAYS` (chaque façon d'écrire et le test qui y passe). `NOT_YET`, qui nommait ceux qui n'y passaient pas encore, est vide et retirée. Une ligne devenue inutile fait échouer aussi. Il refuse aussi de donner un autre nom à `Door` ou à `Changes`, de jeter ce qu'une porte a rendu, et de demander à Git un changement de fichiers ailleurs que par `git_run`, qui le dit.

### Ses limites
- Un second renommage demandé pendant que le premier s'écrit encore : le serveur n'a pas encore entendu parler des fichiers écrits, et ses places peuvent être celles de l'ancien texte.
- Un dossier de notes déplacé pendant que des liens s'y écrivent : une note qui n'est plus à sa place est passée.
- Une base SQLite dont la réponse arrive après qu'on l'a quittée n'est pas annoncée.
- VYRON ne surveille pas le disque : ce qu'un terminal ou une tâche crée n'apparaît dans l'explorateur qu'après « Actualiser ».

## Un geste de la personne
`PersonDid` (P3-05, 28/12/2026) dit que la personne vient de faire elle-même quelque chose dans cette fenêtre, et que c'est fini : elle a enregistré un fichier (`Deed::Saved`) fait un commit (`Deed::Committed`), ou ouvert un fichier dans un onglet (`Deed::Opened`, P4-02b ; pas ceux de la dernière fois, qui reviennent seuls). Les enchaînements et les extensions qui se lancent tout seuls l'écoutent. `FilesChanged` ne suffit pas : il part aussi pour l'enregistrement automatique, un pull ou une remise.

Il n'est dit qu'à deux endroits, là où VYRON apprend que le geste a réussi. Ce qu'un agent, un outil, un enchaînement ou un autre programme écrit n'en est jamais un : c'est ce qui empêche un enchaînement de se relancer lui-même. Comme les autres, il ne donne aucun droit.

## Écouter une chose de plus
Ajouter une ligne à `LISTENERS`. Un nouvel événement entre dans `PlatformEvent` avec son premier auditeur, jamais d'avance.

## Ce qui n'y est pas
Pas d'envoi sur un autre fil, pas d'annulation, pas de rejeu : rien ne s'en sert. Les serveurs de langage gardent leur propre suivi : les problèmes des fichiers du projet quitté restent tant que ces fichiers sont ouverts. Une réponse de l'assistant déjà en route continue : la conversation est celle de la personne.
