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
- Ce qui est arrêté est dit, avec le nom du projet : la commande observée, une compilation, des tests, une vérification en ligne (`Tool::at_work`). Observatory le redit au retour dans le projet ; Test Radar y garde les tests arrêtés.
- Ce que la personne écrivait l'attend dans son projet, jusqu'à la fermeture de VYRON : le message du prochain commit et « Modifier la dernière validation », la note du journal, une entrée de la mémoire du projet, l'étape d'une visite guidée, la mécanique d'un jeu, la commande à observer ou à tester. Une note écrite sans projet ouvert n'est jamais perdue non plus. Les recherches et les filtres s'effacent.
- L'environnement choisi pour les requêtes HTTP reste celui du fichier qui le nomme : il ne passe pas à un autre projet, et ne revient pas seul au premier de la liste.
- Un fichier choisi ailleurs que dans le projet, une base de données ouverte et les terminaux restent.
- Un outil dont la fenêtre est ouverte lit le projet suivant. Il ne prend pas pour cela le fichier d'un onglet resté ouvert de l'ancien : seule la personne le lui demande. À l'approbation, seuls ceux qui lisent Git relisent.
- Dans un projet en ligne, un outil qui lit l'historique attend de savoir s'il est là. S'il manque, l'outil se ferme et dit pourquoi, sans ouvrir d'autre fenêtre.

Les domaines (`crates/vyron-ui/src/domains`) ont chacun **une** liste de leurs outils, qui sert à les faire avancer, à les dessiner et à les prévenir : un outil ajouté là n'est oublié nulle part.

## Un fichier a changé (P1-04, première séance, 26/12/2026)
Un quatrième événement, `FilesChanged`, dit ce qui a été écrit. Avant, chaque écrivain tenait sa propre liste de ce qu'il fallait relire, et en oubliait : un fichier créé n'était pas dans l'explorateur, Git attendait quelques secondes, Code Timeline ne connaissait pas les textes de l'agent.

### Une seule porte pour écrire
`vyron_filesystem::Door` écrit dans un projet. Elle vérifie que rien n'en sort (ni par un lien, ni dans `.git`), écrit le fichier entier ou pas du tout, garde ses versions dans l'historique local, et note ce qu'elle a fait. `close()` rend ces `Changes` : qui a écrit (la personne, l'agent, un outil, Git), quels fichiers (créé, écrit, supprimé, déplacé), et les dossiers où l'on sait seulement que quelque chose a pu changer (`under` : une commande de l'agent, un pull).

| Qui | Comment |
|---|---|
| un outil, pour un fichier | `host.write(racine, chemin, octets)` : une ligne |
| un outil, pour plusieurs | `host.door(racine)`, écrire, puis `host.changed(porte.close())` |
| un outil qui ajoute à un fichier | `rewrite_file` (`vyron-tools`) : encodage gardé, et chaque ligne qui n'a pas changé finit comme avant, même si le fichier mélange les deux fins de ligne ; un fichier illisible, ou ouvert avec des changements, est refusé et laissé tel quel |
| la fenêtre, un moteur | `Door::of_project`, et ses `Changes` vont à `files_changed` |
| la personne, là où elle l'a choisi | `Door::of_person`, jamais pour un texte venu d'un modèle ; la liste de ceux qui l'ouvrent est courte et donne leur raison |

Une porte qui s'arrête sur une erreur rend quand même ce qu'elle avait fait. Si le code oublie de la fermer, un test s'arrête dessus et le journal le note. Un travail perdu en route est dit par `under` : on relit, plutôt que de montrer un ancien texte.

**Un fichier protégé contre l'écriture n'est jamais remplacé par un outil** : la porte le refuse, l'outil dit son nom, et les autres fichiers sont faits. L'agent, lui, le remplace encore, comme avant P1-04 : c'est aussi une question posée au propriétaire. La porte rend aussi la date du fichier telle qu'elle l'a mise en place (`stamp`), prise avant : ce qu'un autre programme écrit juste après n'est pas pris pour le texte de VYRON.

Ce qui est dit, c'est la place d'un fichier sur le disque. Seule exception, un lien que l'on déplace, copie ou supprime : c'est lui qui est dit, pas ce qu'il montre (`paths::itself`).

### Ce que garde Code Timeline
Un enregistrement de la personne garde le nouveau texte. Pour l'agent et les outils, le texte d'avant est gardé aussi, et chaque version dit de qui elle vient. **Un fichier privé** (`.env`, `prod.env`, `.envrc`, une clé, ou un lien vers l'un d'eux) n'y entre pas par la porte, sauf quand la personne l'enregistre elle-même. Accepter une proposition sur un `.env` garde encore l'ancien contenu, comme avant : c'est une question posée au propriétaire.

### Ce que chacun en fait
| Qui écoute | Ce qu'il fait |
|---|---|
| documents | relit le document ouvert sans changement ; pour un document modifié, prévient et ne touche à rien, sauf si le fichier contient toujours le texte sur lequel la personne écrit : il n'y a alors rien à dire. Relit aussi l'image affichée, et l'indentation des fichiers situés sous un `.editorconfig` écrit |
| explorateur | relit les dossiers où quelque chose est apparu ou parti, aussi quand ils sont ouverts par un lien ; tout, si l'on ne sait pas quoi |
| Git | relit son état |
| réglages | les relit si l'un de leurs fichiers est nommé, ou a vraiment changé |
| aperçu | recharge une fois ce qui est servi |
| Code Timeline | relit les versions du fichier montré |

Un auditeur ne fait que noter ; la lecture vient juste après, quand tous ont entendu. Un outil dépose ce qu'il a écrit et la fenêtre le dit à la fin de l'image : sa propre phrase n'est pas effacée. Une action Git qui ne touche aucun fichier (indexer, récupérer) n'annonce rien.

### Le test qui empêche de revenir en arrière
`crates/vyron-core/tests/one_door_to_write.rs` lit les sources : une écriture hors de la porte fait échouer la CI, avec la marche à suivre. Ses listes : `KNOWN` (ce qui n'écrit que dans les dossiers de VYRON, avec sa raison), `OF_PERSON`, `WAYS` (chaque façon d'écrire et le test qui y passe), et `NOT_YET` (ceux qui n'y passent pas encore). Une ligne devenue inutile fait échouer aussi. Il refuse aussi de donner un autre nom à `Door` ou à `Changes`, de jeter ce qu'une porte a rendu, et de demander à Git un changement de fichiers ailleurs que par `git_run`, qui le dit.

### Ce qui reste (deuxième séance)
- `NOT_YET` : l'explorateur, le remplacement dans le projet, ce que change un serveur de langage, les liens et les images Markdown, la mémoire du projet, les visites, l'abandon d'un fichier nouveau dans Git.
- Les serveurs de langage n'apprennent pas encore qu'un fichier non ouvert a changé. La liste de « Aller au fichier », une recherche affichée et Neovim non plus.
- Data Viewer et Hex View ouverts gardent ce qu'ils ont lu jusqu'à ce qu'on les relise. Un `.editorconfig` ramené par Git ne change l'indentation d'un document ouvert qu'à sa prochaine ouverture.
- VYRON ne surveille pas le disque : ce qu'un terminal ou une tâche crée n'apparaît dans l'explorateur qu'après « Actualiser ».

## Écouter une chose de plus
Ajouter une ligne à `LISTENERS`. Un nouvel événement entre dans `PlatformEvent` avec son premier auditeur, jamais d'avance.

## Ce qui n'y est pas
Pas d'envoi sur un autre fil, pas d'annulation, pas de rejeu : rien ne s'en sert. Les serveurs de langage gardent leur propre suivi : les problèmes des fichiers du projet quitté restent tant que ces fichiers sont ouverts. Une réponse de l'assistant déjà en route continue : la conversation est celle de la personne.
