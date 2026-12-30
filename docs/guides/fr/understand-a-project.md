# Comprendre un projet

[English](../en/understand-a-project.md) · **Français** · [Español](../es/understand-a-project.md) · [Tous les guides](../../../README.fr.md#guides)

Ces outils lisent le projet sur votre ordinateur. L'accueil d'un projet ouvert commence par sa santé et ouvre en un clic la recherche par le sens, *Hotspots*, *Knowledge Map*, *Project Memory* et l'agent. Le menu *Comprendre* réunit toutes ces vues ; celles marquées *Outils* sont dans le menu voisin, et la palette les connaît toutes.

## Par où commencer

*Comprendre › Santé du projet* résume tout, dans l'ordre où le traiter : des secrets laissés dans le code, des dépendances avec une faille connue, des tests en échec, des fichiers que plus personne de présent ne connaît… Chaque étape nomme ses fichiers, ouvre son outil, et une note de A à E résume l'ensemble.

VYRON garde la note de chaque jour où le projet est ouvert, sur votre ordinateur. À partir du deuxième jour, une courbe la montre sur 90 jours ; passez la souris sur un jour pour voir ce qui lui a coûté des points. Un dossier auquel vous n'avez pas fait confiance est lu sans Git : sa note, partielle, n'est pas gardée.

La fenêtre signale aussi les points chauds qui se dégradent, par rapport à un mois plus tôt (ou au premier jour connu, s'il a au moins une semaine). Un fichier y figure quand deux de ces trois signes sont réunis : il change plus souvent, il a grossi, ou des personnes qui y ont écrit ne sont plus là. Un message le dit une fois, le jour où VYRON le découvre. Se dégrader ne retire pas de points en soi.

Avant de valider, la vue Git dit la même chose de votre seul changement, et ce que la note deviendrait : voir [Comprendre un changement](git.md#comprendre-un-changement).

## Demander où se trouve quelque chose

*Comprendre › Recherche par le sens*, ou la barre sous la santé du projet : posez une question avec vos mots, comme « Où calcule-t-on le prix d'une commande ? ». VYRON montre les extraits de code les plus proches par le sens, même s'ils n'emploient aucun de ces mots, et un clic ouvre le fichier à la bonne ligne.

Cette recherche a besoin d'un modèle de vectorisation (*embeddings*), que vous choisissez la première fois. Avec [Ollama](https://ollama.com) sur votre ordinateur, `ollama pull embeddinggemma` le télécharge et votre code n'en sort pas. Chez un autre fournisseur, la fenêtre dit à quelle adresse partent les extraits. Dans tous les cas, les fichiers privés (`.env`, clés) sont laissés de côté et les secrets reconnus sont masqués. La première question fait lire tout le projet au modèle ; les suivantes, seulement ce qui a changé.

Le projet est lu en entier, jusqu'à 100 000 extraits (environ trois millions de lignes). La première lecture d'un grand projet prend du temps : vous pouvez l'arrêter, ce qui est lu est gardé et la question suivante reprend là. Pour aller plus vite, indiquez un dossier dans le champ *Dans le dossier*.

L'agent se sert du même modèle quand il cherche dans le projet ; il ne lui fait pas lire plus de 4 000 nouveaux extraits par question, et sait ce qui n'est pas encore lu. Pour l'arrêter, pour lui comme pour vous : *Changer de modèle*, puis *Ne plus utiliser de modèle*.

## Le code et son histoire

| Outil | Touche | Ce qu'il montre |
| --- | --- | --- |
| Code Timeline | `Ctrl+Alt+T` | chaque version d'un fichier, depuis Git et vos enregistrements |
| Hotspots | | les fichiers à la fois gros et souvent modifiés |
| Knowledge Map | `Ctrl+Alt+H` | qui connaît quel code, et le bus factor |
| Project Graph | `Ctrl+Alt+P` | les fichiers et leurs imports, avec les cycles ; l'architecture, et ce qui la rendrait plus simple ; la fiche d'un fichier ou d'une fonction : son code, son histoire, ses tests, ses liens, ses failles, les agents qui y travaillent, ses points lents, ce qui le construit |
| Qu'est-ce qui peut casser ? | `Alt+Maj+F12` | avant de modifier la fonction du curseur : le code qui en dépend et les tests qui passent par elle |
| Code Radar | `Ctrl+Alt+R` | les `TODO` et `FIXME` avec leur âge, et les secrets oubliés |
| Repo Weight | | ce qui alourdit le dépôt, et quoi faire |

Dans *Project Graph*, choisissez un fichier puis une de ses fonctions, ou cherchez-la par son nom. Sa fiche montre son code et les commits qui l'ont changée. Elle dit aussi ce qui l'utilise, les tests qui l'essaient, même à travers d'autres fonctions, et ce qu'elle utilise. C'est lu dans votre code, sans IA et sans rien lancer. Un « ? » marque un lien incertain : c'est peut-être une autre fonction du même nom. « Aucun test trouvé » veut dire que VYRON n'en voit pas.

Avant de modifier une fonction, placez-y le curseur et appuyez sur `Alt+Maj+F12` : sa fiche dit combien de tests passent par elle, le code qui en dépend, et les tests qui échouaient déjà. S'il n'y en a aucun, écrivez-en un d'abord.

Sur le dessin, un bouclier marque un fichier où *Security Scanner* trouve un problème, et une fusée un fichier où un agent travaille ou attend votre accord. La fiche donne la ligne exacte, et mène à la conversation de l'agent.

L'onglet *Architecture* regarde les parties du projet : ses crates en Rust, ses dossiers ailleurs. Il dit combien se tiennent, lesquelles s'utilisent en cercle, et quelle part des fichiers un changement peut toucher. En dessous, VYRON propose des fichiers à déplacer ou des liens à couper. Cochez-en : les nombres de la colonne d'à côté disent ce que cela donnerait. Rien n'est modifié ; un clic sur un lien ouvre le fichier à reprendre.

Un projet peut aussi se donner ses propres règles : quelle partie n'en utilise jamais une autre, ou n'en utilise que certaines. *Écrire des règles*, au même endroit, crée `.vyron/architecture.toml`, qui part avec le code :

```toml
format = 1

[[rule]]
from = ["src/ui"]
never = ["src/database"]
why = "La fenêtre demande aux services."

[[rule]]
from = ["src/core"]
only = ["src/text"]
```

Un lieu est un dossier ou un fichier, depuis la racine du projet ; `*` vaut n'importe quoi dans un nom (`crates/*/src`). `only` laisse toujours une partie s'utiliser elle-même. Les tests peuvent tout utiliser. L'onglet montre chaque lien qui enfreint une règle, avec sa raison, et un clic mène à la ligne. Il prévient aussi quand une règle nomme un dossier qui n'existe pas : renommé, ou mal écrit, il ne protège rien. L'IA reçoit ces règles avant d'écrire, et l'étape `check = "architecture"` d'un [enchaînement](../../platform/workflow-engine.md) s'arrête si l'une est enfreinte.

Plus bas, deux listes :
- *Fichiers qui font plusieurs choses à la fois* : dans chacun, des groupes de fonctions ne se servent jamais les uns des autres. Chaque groupe a au moins 100 lignes et pourrait avoir son propre fichier.
- *Données qui passent d'une partie à l'autre* : pour chaque type, la partie qui le définit, celles qui le donnent et celles qui l'utilisent. Un clic montre où. Écrivez le nom d'un type ou d'une partie pour le trouver.

*Comparer avec…* met en face le dernier commit, une version ou une autre branche, et liste les liens apparus et disparus depuis.

Une flamme marque un fichier dont une fonction coûte cher, une fois mesurée dans *Performance Observatory*, onglet *Par fonction*. La fiche dit aussi quel enchaînement, ou quel job de votre CI, essaie ou construit ce que vous regardez, et quel fichier en sort : un clic mène à l'étape, ou à l'installateur gardé.

Vous pouvez aussi poser une question à l'IA sur ce que vous regardez : le projet, un fichier ou une fonction. Sous la réponse, VYRON liste les éléments qu'elle cite : un clic y mène. Si elle n'en cite aucun, ou en invente un, c'est dit.

Renommez ou déplacez le dossier d'un projet : VYRON retrouve sa courbe de santé, ses tests passés, le dernier contrôle de ses dépendances et l'index de la recherche par le sens. Une copie du projet commence sans rien : les deux ne se mélangent pas. Si vous effacez un projet puis le clonez de nouveau, VYRON demande si c'est le même. Le dossier déplacé, lui, redemande votre confiance.

## Dépendances et compilations

- *Dependency Guardian* (`Ctrl+Alt+G`) : chaque dépendance, sa dernière version et ses failles connues, celles de ce qu'elle apporte comprises. *Licences* range tous les composants selon ce que leur licence demande, avec qui apporte chacun ; elles sont lues sur votre ordinateur, sans rien envoyer. *Exporter le SBOM* écrit tout cela dans un fichier CycloneDX.
- *Visual Pipeline* (*Outils*) : la CI du projet dessinée en graphe, avec ses vingt dernières exécutions sur GitHub, GitLab, Gitea ou Forgejo, leurs journaux et leurs erreurs. *Relancer* demande un compte relié, puis votre accord.
- *Changelog Writer* (*Outils*, `Ctrl+Alt+Y`) : les commits depuis la dernière étiquette, rangés en journal des modifications ; *Préparer la version…* met le numéro dans les fichiers, enregistre et étiquette ([comment](git.md#préparer-une-version)).

## Partager ce que vous savez

- *Project Memory* (`Ctrl+Alt+M`) : notes et décisions, pour le projet ou épinglées à une ligne (`Ctrl+Alt+K`), gardées dans `.vyron/memory.json`. L'assistant les lit. Votre équipe y répond, et *Régler* sort une note de la liste sans la perdre. Ce que les autres ont écrit depuis votre dernière lecture est marqué *Nouveau*. Deux branches ont écrit des notes chacune de leur côté : à la fusion, VYRON garde tout et règle lui-même le conflit de ce fichier. *Histoire* dit ce que chacune est devenue, lu dans les commits : qui l'a écrite, ce qu'elle disait avant, qui l'a réglée ou retirée.
- *Code Tours* (`Ctrl+Alt+O`) : une visite du code, pas à pas, gardée dans `.tours/`.
- *Work Journal* (*Outils*, `Ctrl+Alt+A`) : vos journées, gardées sur votre ordinateur ; le point du matin est écrit pour vous.
