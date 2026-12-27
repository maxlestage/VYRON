# VYRON — comment VYRON parle à un modèle

*P2-02 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-ai` (les fournisseurs), `crates/vyron-agent` (la porte, le contexte, l'agent), `crates/vyron-ui` (les demandes). Le choix de ce qui part : [le contexte](context-engine.md).*

## Le chemin d'une demande
1. **Vous demandez.** Rien ne part sans cela ; la complétion est une option, que vous allumez.
2. **Le contexte se choisit**, dans la place que prend le modèle.
3. **Un fichier privé demande votre accord** avant d'aller chez un fournisseur en ligne.
4. **La porte masque les secrets** (`vyron-agent/src/door.rs`), puis envoie. Il n'y en a pas d'autre.
5. **La réponse arrive**, morceau par morceau. Vous pouvez l'arrêter.
6. **Rien ne s'applique seul** : une modification se relit avant d'être écrite.

## La porte
`vyron-ai` n'envoie que des messages passés par un masque, et seule la porte en donne un.

- **Un secret se cherche dans le texte entier**, pas dans le morceau envoyé : une clé coupée en deux est masquée aussi. Un secret vu dans un texte est masqué dans les autres.
- **La réponse se lit** (`Back::Text`) : les secrets sont des points, et aucun ne revient.
- **La réponse devient du code** (`Back::Code`) : chaque secret a une marque, et sa vraie valeur reprend sa place. Si une marque manque ou est abîmée, rien n'est proposé, et VYRON dit pourquoi.

Un secret que VYRON ne reconnaît pas partirait tel quel : c'est écrit dans le guide, et c'est pour cela que ce qui part se montre.

## Qui demande, et ce que vous voyez
| Qui | Ce qui accompagne la demande | Où c'est dit |
|---|---|---|
| L'assistant, la modification du code | vos lignes, ce qu'elles utilisent, les problèmes, les notes de l'équipe, les règles | une liste sous la réponse |
| L'agent, un agent externe | la même chose, puis ce qu'il demande à lire | une liste sous son travail, et ses étapes |
| La complétion | le code autour du curseur et ce qu'il utilise | au survol de sa marque |
| La relecture, le message d'un commit | vos changements, fichier par fichier | une liste, et ce qui n'est pas parti |
| Les outils (Decoder, scanners, studios, terminal, traduction) | ce que montre l'outil | *Voir le texte envoyé à l'IA*, sous la réponse |

Un outil passe par `Host::ask_ai` ou `Host::ask_ai_about`, et reçoit un `AiJob`. Celui-ci garde le texte envoyé, chaque secret en points.

## Les fournisseurs
Le catalogue (`vyron-ai/src/catalog.rs`) dit, pour chacun, son adresse, s'il demande une clé et la longueur qu'il accepte. Un modèle peut tourner sur votre ordinateur ; une adresse à vous convient aussi. Les clés sont dans le trousseau du système. Aucun fournisseur n'est nécessaire à VYRON : sans IA, tout le reste marche.

## La mission de l'agent
Une mission a un objectif, un niveau et des limites (`vyron-agent/src/mission.rs`) : étapes, temps, jetons, fichiers modifiés, commandes et tests. Elles se règlent sous la question et sont gardées sous `[ai.mission]` dans vos réglages ; zéro veut dire « pas de limite », sauf pour les étapes, où il suit le niveau de réflexion. Un projet ne peut pas les changer.

À une limite, l'agent attend votre réponse : autant encore, ou la fin. Le temps d'attente n'est pas compté. Étapes, temps et jetons sont vérifiés avant de demander une nouvelle étape au modèle ; un fichier l'est avant d'être changé, une commande avant de partir.

Son niveau dit ce qu'elle peut faire seule, et ce sont les outils qui l'arrêtent : [les niveaux d'autonomie](autonomy-levels.md). Un [rôle](autonomy-levels.md#les-rôles) la limite de la même façon : Architecture, Relecture et Sécurité ne font que lire, Tests n'écrit que des tests, Documentation que des documents, Version que ce qui change avec un numéro de version. Chacun commence avec ce que VYRON sait déjà de son travail, et rend une preuve que VYRON vérifie (`vyron-agent/src/tools/work.rs` et `written.rs`). L'outil `measure` lance une commande cinq fois, avec un seul accord, et compare avec ce qu'elle prenait avant (`vyron-agent/src/speed.rs`). L'outil `changes` leur donne les changements comme Git les écrit, sans les lignes des fichiers privés (`vyron-agent/src/tools/changed.rs`).

À la fin, VYRON rend son propre constat (`vyron-agent/src/verdict.rs`), sans croire les mots de l'agent. Une mission n'est « prouvée » que si des tests lancés par l'outil `run_tests` ont réussi après le dernier changement, et si aucun test en échec n'a été laissé de côté. Le constat dit aussi quels secrets sont ajoutés, quels fichiers relire en premier et ce que personne n'a vérifié. Les tests d'un agent externe ne sont pas vus par VYRON : son travail n'est jamais annoncé comme prouvé. Le journal et la conversation gardée le répètent.

Une même mission peut être donnée deux fois, au même agent ou à un autre (`vyron-agent/src/solutions.rs`). La seconde ne reçoit rien de la première et travaille toujours dans une copie. Pour comparer, VYRON refait lui-même les changements acceptés de chacune dans une copie neuve, y lance la commande de tests du projet derrière le mur quand il y en a un, et relit la santé. Si l'une échoue, il lance aussi les tests du projet tel qu'il est : un test qui échouait déjà n'est reproché à personne.

Plusieurs missions peuvent avancer en même temps dans un projet, chacune dans sa conversation : [plusieurs agents en même temps](multi-agent-system.md).

## Ce qui reste d'un lancement à l'autre
La conversation de chaque projet est écrite un instant après chaque message et chaque action de l'agent (`vyron-panels/src/talk.rs` pour ce qui est gardé, `vyron-ui/src/talk.rs` pour quand). Une mission sans fin écrite est une mission interrompue : VYRON la propose, et ne la relance jamais seul. Le modèle reçoit alors la liste de ce qui a été fait, pas ce qui avait été lu ; ce qui était dépensé compte toujours dans ses limites.

Le fichier porte le nom de l'identité du projet, dans les données de VYRON. La fenêtre qui le montre en tient le verrou.

## Ce qui empêche un retour en arrière
- `the_door_is_the_only_way_to_a_model` lit le code, et refuse une demande qui contourne la porte.
- `a_tool_that_asks_shows_what_it_sent` lit le code, et refuse un outil qui demande sans montrer.
- `a_tool_sends_no_secret_even_encoded` compare ce qui est montré à ce qu'un faux modèle a reçu.
- `a_mission_tells_its_limits_and_stops_at_them` : une mission dit ses limites avant de partir, et s'y arrête.
- `a_mission_cut_by_the_end_of_vyron_is_resumed` : une mission coupée se retrouve, avec ce qui était fait.
- `a_mission_without_a_test_after_its_changes_is_not_proved` : dire « tous les tests passent » ne suffit pas.
- `the_changes_are_read_as_git_writes_them` : un programme réglé dans Git ne change pas ce qui part.

## Ce qui en est gardé

La liste vit avec la réponse. Le nom de chaque fichier envoyé et le nombre de ses lignes restent aussi dans [le journal de l'IA](../architecture/storage-architecture.md#le-journal-de-lia), d'un jour à l'autre, avec ce que l'agent a fait et ce que vous avez répondu. Les textes, eux, n'y sont pas.

## Ce qui n'y est pas encore
- **Un agent qui travaille seul**, derrière un mur : [ceux de Linux et de macOS](../security/sandboxing.md) sont là, P2-12 apporte celui de Windows. La copie est faite : [dans le projet, ou dans une copie](autonomy-levels.md#dans-le-projet-ou-dans-une-copie).
- **Une mission découpée par VYRON entre plusieurs agents** : c'est vous qui confiez chaque mission ([plusieurs agents en même temps](multi-agent-system.md)).
