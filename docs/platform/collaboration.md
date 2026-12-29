# VYRON : travailler à plusieurs

*Ce que VYRON partage entre les personnes d'un projet, par où cela passe, et ce qui arrive quand deux personnes écrivent en même temps (phase 5, 29/12/2026).*

La phase 5 commence par ce qui passe par Git et par les sites Git, sans serveur de VYRON : c'est la réponse à la question 11 de [la feuille de route](../feuille-de-route-4.0.md). Travailler seul ne demande rien de tout cela, et rien ne part sans un envoi de votre part.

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

## Ce qui attend un serveur

La présence, le travail en direct dans le même fichier, les équipes et leurs droits viennent avec le serveur de la phase 6. D'ici là, les droits sont ceux du site Git : qui peut lire, écrire et fusionner s'y décide, et VYRON ne les contourne pas.
