# VYRON — plusieurs agents en même temps

*P2-18 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-agent/src/claims.rs` (qui a quel fichier), `crates/vyron-agent/src/lib.rs` (où un agent attend), `crates/vyron-panels/src/team.rs` (la liste), `crates/vyron-ui/src/team.rs` (la fenêtre).*

## La règle
**Un fichier a un seul agent à la fois, et vous seul le libérez.** Un agent prend un fichier au moment où il va le changer. Il le garde jusqu'à ce que ses changements soient écrits ou refusés. Un autre agent qui veut ce fichier attend son tour, ou travaille sur autre chose.

## Ce que vous voyez
Dès qu'il y a deux conversations, une liste apparaît en haut de l'assistant. Chaque ligne dit ce qui a été demandé et où en est l'agent.

| État | Ce que cela veut dire |
|---|---|
| Travaille | il avance |
| Attend un fichier, une place, ou d'être seul | un autre agent passe avant lui, et la ligne le nomme quand c'est un fichier |
| Vous attend | une question à laquelle vous seul pouvez répondre |
| À relire | des changements proposés, avec le constat de VYRON : prouvé par les tests, ou non |
| Terminé, Arrêté, Échec, Interrompu | rien n'avance plus ; « Prouvé par les tests » n'est écrit que si les tests le prouvent |

Un clic montre la conversation, un autre arrête son agent seul. Une conversation dont il reste quelque chose à décider ne se retire pas de la liste. Quand un agent que vous ne regardez pas a besoin de vous, ou finit, la barre d'état le dit une fois.

## Comment ils ne se marchent pas dessus
- **Un nombre de places.** Trois agents travaillent à la fois ; les suivants attendent. Le nombre se règle avec les limites de la mission (`ai.mission.agents`, de 1 à 8).
- **Chacun sa copie.** Un agent qui démarre à côté d'un autre travaille dans une copie du projet, même si vous avez choisi *Dans le projet*. Celui qui écrit dans le projet lui-même travaille seul.
- **Il repart de ce que l'autre a écrit.** Après l'attente, sa copie reçoit ce qui a changé dans le projet, sauf les fichiers qu'il a changés lui-même. Si le fichier attendu a changé, il doit le relire avant de l'écrire.
- **Pas d'attente sans fin.** Si deux agents s'attendent l'un l'autre, le second reçoit un refus, et fait autrement ou s'arrête en le disant.
- **Ce qu'une commande change** est regardé à la fin : un fichier déjà pris par un autre agent n'est pas repris, et il est nommé.
- **Une panne reste chez elle.** Un agent qui échoue, ou que vous arrêtez, rend les fichiers pour lesquels rien n'attend. Les autres continuent.

## D'un lancement à l'autre
Les conversations de tous les agents d'un projet sont gardées ensemble. Si VYRON se ferme pendant qu'un agent travaille, sa ligne dit « Interrompu » au retour. Rien ne repart seul.

## Ce que cela ne fait pas
- VYRON ne découpe pas une demande entre plusieurs agents, et n'en lance aucun de lui-même.
- Un agent externe travaille seul : il ne démarre pas pendant qu'un agent de VYRON travaille, et l'inverse attend. Il peut demander à VYRON ce qu'il comprend du projet (`vyron-agent/src/lend.rs`), jamais lui faire faire quelque chose.
- Un serveur d'outils (MCP) de la personne ne sert qu'à une mission : chaque agent démarre les siens (`vyron-agent/src/servers.rs`) et les arrête en finissant. Deux agents ne s'attendent pas pour un même outil.
- Vous, vous n'attendez jamais : un fichier que vous changez pendant ce temps est signalé comme un conflit, comme avant.
- Deux fenêtres de VYRON sur le même projet ne se voient pas.
- Attendre un autre agent ne compte pas dans le temps de la mission.

## Ce qui empêche un retour en arrière
- `two_missions_change_one_file_one_after_the_other`, `one_that_fails_does_not_stop_the_other` et `two_missions_never_wait_for_each_other` : le moteur.
- `two_agents_that_want_one_file_go_one_after_the_other` : la même chose dans la fenêtre, jusqu'au fichier écrit.
- `the_agents_beside_are_found_again` : après la fermeture de VYRON.
- `a_state_is_said_in_words_and_never_more_than_it_is` : un travail sans preuve n'est jamais dit prouvé.
- `a_copy_catches_up_with_the_project` : la copie suit le projet, sans perdre ce que l'agent a fait.
