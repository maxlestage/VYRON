# VYRON : travailler à plusieurs

*Ce que VYRON partage entre les personnes d'un projet, par où cela passe, et ce qui arrive quand deux personnes écrivent en même temps (phase 5, 29/12/2026).*

La phase 5 a commencé par ce qui passe par Git et par les sites Git, sans serveur : c'est la réponse à la question 11 de [la feuille de route](../feuille-de-route-4.0.md). Une équipe peut y ajouter le sien. Travailler seul ne demande rien de tout cela, et rien ne part sans un envoi de votre part.

## Ce qui se partage aujourd'hui

| Quoi | Où | Comment les autres l'ont |
|---|---|---|
| Notes, décisions, points d'attention, leurs réponses | `.vyron/memory.json` | avec le code, par Git |
| Visites guidées, règles du projet, tâches, enchaînements | `.vyron/`, `.tours/`, `vyron.workflow.toml` | avec le code, par Git |
| [Demandes de fusion](../guides/fr/merge-requests.md), leurs commentaires et leurs avis | le site Git | par le site, avec votre compte |

Ce qui reste sur votre ordinateur : ce que vous avez déjà lu, vos réglages, vos clés, vos conversations avec l'IA, l'historique de Code Timeline.

## Les discussions

Une note a des réponses, et quelqu'un la règle quand elle n'a plus à être lue. Une note réglée reste dans le fichier : elle sort de la liste, de la marge du code et de ce que l'assistant reçoit.

Un VYRON plus ancien ne montre pas les réponses, et les garde telles quelles.

Chaque note et chaque réponse a un numéro, la milliseconde où elle a été écrite. VYRON retient sur l'ordinateur ceux que vous avez lus ; les autres, écrits par d'autres que vous, sont *Nouveaux*. À la première ouverture d'un projet, rien n'est nouveau.

## Les tâches

Une note peut être **à faire**, par quelqu'un ou par personne encore : cochez-le en l'écrivant. *Project Memory* les montre à part, *C'est fait* les règle, et la console de l'équipe commence par les vôtres. Une tâche reste une note, avec ses réponses et les fichiers dont elle parle : elle voyage par Git, et un VYRON plus ancien la montre comme une autre.

## L'histoire des décisions

*Histoire*, dans *Project Memory*, dit ce que les notes et les décisions sont devenues : écrites, changées (avec ce qu'elles disaient avant), réglées, rouvertes, retirées, par qui et dans quel commit. Elle se lit dans les commits de `.vyron/memory.json` (`crates/vyron-understand/src/past.rs`) : quiconque a le projet a la même, et une décision retirée s'y retrouve. Les cinq cents derniers commits du fichier sont lus. Ce qui n'est dans aucun commit n'y est pas encore.

## Quand deux personnes écrivent en même temps

Il n'y a pas de fusion automatique générale : chaque sorte de fichier a sa règle.

- **Le code** : Git le fusionne, et ses conflits sont pour vous.
- **Les notes** : VYRON les réunit, parce qu'elles sont une liste et non un texte. Il lit les trois versions que Git garde (celle d'avant, la vôtre, celle qui vient), les réunit, écrit le résultat et le marque comme réglé dans Git.

Pour les notes, rien d'écrit ne se perd :

- les ajouts et les réponses des deux côtés restent ;
- une note effacée d'un côté et modifiée ou répondue de l'autre reste ;
- une note dont les deux côtés ont changé le texte garde le vôtre, et l'autre devient une réponse, *Sur l'autre branche* : à vous de choisir.

Si l'une des trois versions ne se lit pas, VYRON ne touche à rien : le conflit de Git reste.

## Les demandes de fusion

VYRON les lit et y répond sur GitHub, GitLab, Gitea et Forgejo (`crates/vyron-forge/src/reviews.rs`, un contrat commun aux quatre). Trois règles :

- rien ne part sans un geste de votre part, chaque chose une seule fois, jamais réessayée d'elle-même ;
- un avis, un commentaire de ligne et une fusion nomment le commit que vous avez lu : si d'autres sont arrivés, le site refuse ;
- quand un site refuse, ce que vous avez écrit reste dans la fenêtre.

[Qui est qui](identity.md) dit d'où viennent les noms, et pourquoi aucun ne donne un droit.

## Avec un serveur

Une équipe qui a [son serveur](server.md) le rejoint dans la fenêtre *Équipe* (`crates/vyron-tools/src/team.rs`). Rien n'est partagé avant que la personne ne le dise, projet par projet ; le serveur reçoit l'adresse Git du projet sans le nom ni le mot de passe qui l'ouvrent.

**Qui est là.** Les autres personnes du projet sont dans la barre d'état. Le fichier que vous regardez n'est dit que si vous cochez la case, et jamais celui qui garde des secrets.

**Les notes se réunissent toutes seules**, par la même règle qu'à la fusion. VYRON connaît trois choses : ce qui a été réuni la dernière fois, ce qui est ici, ce qu'a le serveur. Il garde ce que chacun a écrit depuis. Ce qui a été réuni est gardé sur l'ordinateur : une note effacée sans connexion l'est bien au retour, au lieu de revenir.

**Sans connexion**, tout continue. VYRON réessaie seul, après une seconde, puis deux, puis quatre, jusqu'à une minute ; ce que vous avez écrit part, et ce que vous avez manqué arrive une fois.

**Un invité** a les notes des autres, et les siennes restent sur son ordinateur.

`.vyron/memory.json` reste dans Git : qui n'a pas le serveur a les mêmes notes, avec le code.

## Ce qui n'y est pas encore

Le travail en direct dans le même fichier. Le serveur sait réunir une liste de notes ; deux curseurs dans un même texte demandent autre chose, et la question n'est pas posée avant qu'une équipe s'en serve.

Sans serveur, les droits sont ceux du site Git : qui peut lire, écrire et fusionner s'y décide, et VYRON ne les contourne pas.
