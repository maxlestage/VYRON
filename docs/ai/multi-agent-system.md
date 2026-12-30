# VYRON — plusieurs agents

*P2-18 et P9-01 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27 et 29/12/2026. Le code : `crates/vyron-agent/src/claims.rs` (qui a quel fichier), `crates/vyron-agent/src/lib.rs` (où un agent attend), `crates/vyron-panels/src/team.rs` (la liste), `crates/vyron-ui/src/team.rs` (la fenêtre), `crates/vyron-agent/src/relay.rs` (une mission à plusieurs).*

Deux façons d'en employer plusieurs : **en même temps**, chacun sa mission, ou **l'un après l'autre**, sur la même.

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

## Une mission, plusieurs agents l'un après l'autre
Sous la question, *→ +* ajoute un agent après le premier, cinq au plus. *Équipe conseillée* propose ceux qui vont à votre demande, d'après ses mots et sans modèle (`vyron-agent/src/relay.rs`, `advised`) : un bug donne Débogage puis Relecture, une lenteur Performance puis Relecture, une faille Sécurité, Développement puis Relecture, et le reste Architecture, Développement puis Relecture. Les noms sont écrits avant le clic, et vous les changez.

- **Chacun reçoit ce que les précédents ont rendu** : leurs mots, ce que VYRON en a vérifié, les fichiers changés et l'état des tests. Il ne reçoit pas toute leur conversation.
- **Chacun garde son métier.** Un rôle qui ne fait que lire n'écrit rien, même si un autre de l'équipe écrit : la règle est [celle des rôles](autonomy-levels.md), agent par agent.
- **Une seule copie, un seul budget.** Tous travaillent sur les mêmes changements, hors du projet ; vous les acceptez à la fin. Au niveau 2, rien n'est lancé et ce que l'un propose est lu par le suivant.
- **Un retour, pas deux.** Celui qui relit peut renvoyer le travail au dernier qui change des fichiers. Après cette correction, on continue. S'il demande encore quelque chose à la fin, c'est écrit dans le constat, et le travail n'est pas dit prouvé.
- **Le constat est celui de l'ensemble** : les tests, les secrets et les fichiers changés, quel que soit l'agent qui a fini.
- **Une limite atteinte, un arrêt ou une panne** finit la mission entière. Ce qui était fait reste à relire.
- **Reprise.** Une équipe interrompue par la fermeture de VYRON recommence depuis le premier agent : la copie est perdue avec elle.

Une limite à connaître : ce qu'une commande change est repris si un agent de l'équipe avait le droit de le changer, pas seulement celui qui l'a lancée.

## D'un lancement à l'autre
Les conversations de tous les agents d'un projet sont gardées ensemble. Si VYRON se ferme pendant qu'un agent travaille, sa ligne dit « Interrompu » au retour. Rien ne repart seul.

## Ce que cela ne fait pas
- VYRON propose une équipe, et n'en lance aucune de lui-même. Il ne découpe pas une demande en plusieurs missions.
- Un agent externe travaille seul : il ne démarre pas pendant qu'un agent de VYRON travaille, et l'inverse attend. Il peut demander à VYRON ce qu'il comprend du projet (`vyron-agent/src/lend.rs`), jamais lui faire faire quelque chose.
- Un serveur d'outils (MCP) de la personne ne sert qu'à une mission : chaque agent démarre les siens (`vyron-agent/src/servers.rs`) et les arrête en finissant. Deux agents ne s'attendent pas pour un même outil.
- Vous, vous n'attendez jamais : un fichier que vous changez pendant ce temps est signalé comme un conflit, comme avant.
- Deux fenêtres de VYRON sur le même projet ne se voient pas.
- Attendre un autre agent ne compte pas dans le temps de la mission.

## Ce qui empêche un retour en arrière
- `the_work_goes_from_one_to_the_next_and_back_once`, `what_is_still_asked_at_the_end_is_told`, `each_keeps_to_its_own_work`, `what_is_proposed_is_read_by_the_next` et `a_limit_ends_the_whole_mission` : une mission à plusieurs, dans le moteur.
- `several_agents_do_a_mission_one_after_the_other` : la même chose dans la fenêtre, jusqu'au fichier écrit ; `a_mission_of_several_agents_is_resumed_by_all` : après la fermeture de VYRON.
- `two_missions_change_one_file_one_after_the_other`, `one_that_fails_does_not_stop_the_other` et `two_missions_never_wait_for_each_other` : le moteur.
- `two_agents_that_want_one_file_go_one_after_the_other` : la même chose dans la fenêtre, jusqu'au fichier écrit.
- `the_agents_beside_are_found_again` : après la fermeture de VYRON.
- `a_state_is_said_in_words_and_never_more_than_it_is` : un travail sans preuve n'est jamais dit prouvé.
- `a_copy_catches_up_with_the_project` : la copie suit le projet, sans perdre ce que l'agent a fait.
