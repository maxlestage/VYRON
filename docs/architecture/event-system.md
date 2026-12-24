# VYRON — les événements de la plateforme

*P1-03 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 24/12/2026. Le code : `crates/vyron-event-bus` (l'envoi) et `crates/vyron-ui/src/heard.rs` (la liste de ceux qui écoutent).*

## Ce que cela change
Le projet d'une fenêtre change : on en ouvre un autre, on le ferme, on l'approuve. Avant, chaque partie s'en apercevait seule, souvent quand sa fenêtre se dessinait. Un outil fermé, ou au milieu d'une tâche, gardait donc quelque chose du projet quitté et le montrait, ou l'écrivait, dans le suivant. Maintenant, chacune l'apprend au moment où cela arrive.

## Les trois événements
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

## Écouter une chose de plus
Ajouter une ligne à `LISTENERS`. Un nouvel événement entre dans `PlatformEvent` avec son premier auditeur, jamais d'avance.

## Ce qui n'y est pas
Pas d'envoi sur un autre fil, pas d'annulation, pas de rejeu : rien ne s'en sert. Les serveurs de langage gardent leur propre suivi : les problèmes des fichiers du projet quitté restent tant que ces fichiers sont ouverts. Une réponse de l'assistant déjà en route continue : la conversation est celle de la personne.
