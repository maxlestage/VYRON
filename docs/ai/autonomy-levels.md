# VYRON — les niveaux d'autonomie de l'agent

*P2-08, P2-09 et P2-15 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-platform-core/src/permission.rs` (la règle), `crates/vyron-agent/src/rule.rs` et `tools.rs` (où elle arrête), `crates/vyron-panels/src/mission.rs` (où vous choisissez), `crates/vyron-agent/src/aside.rs` (la copie).*

## La règle
**Un niveau retire des droits ; il n'en donne jamais**, sauf une seule réponse, dite plus bas : au niveau 4, vous avez accepté d'avance ce qui tourne derrière le mur. Ce que l'agent peut faire est décidé par une seule règle, la même pour tous les outils. Le niveau passe après elle : il répond comme elle, ou il refuse. Monter de niveau ne peut donc pas ouvrir un fichier que la règle ferme, ni supprimer une question qu'elle pose.

## Les niveaux
| Niveau | Ce que fait l'agent seul | Ce qui est refusé, quoi qu'il essaie |
|---|---|---|
| 1. Elle conseille | lire, chercher, expliquer | changer un fichier, lancer un programme |
| 2. Elle propose | la même chose, et préparer des changements | écrire sur le disque, lancer un programme |
| 3. Elle agit | changer les fichiers des dossiers que vous lui donnez | changer un fichier ailleurs |
| 4. Elle travaille seule | dans une copie : changer les fichiers des dossiers donnés, lancer ses commandes et ses tests derrière [le mur](../security/sandboxing.md) | la même chose qu'au niveau 3 ; et rien n'entre dans le projet avant votre relecture |
| 5. Plusieurs agents | — | pas encore ouvert : VYRON ne partage pas une mission seul. Vous pouvez déjà en confier plusieurs à la fois, chacune à son niveau, ou en faire passer une d'un agent au suivant, dans l'ordre que vous choisissez : [plusieurs agents](multi-agent-system.md) |

Au niveau 3, une commande, un fichier privé et un fichier qui exécute du code demandent encore votre accord, un par un.

## Le niveau 4
Choisir ce niveau, c'est répondre d'avance à **une** question : « cette commande peut-elle partir ? », et seulement quand elle est **derrière le mur, dans la copie, sans Internet**. Une commande n'y lit ni vos fichiers ni vos clés, et ne change que la copie, que vous relisez.

- **Ce qui vous est encore demandé** : Internet, vos serveurs d'outils, une limite atteinte. L'agent attend alors votre réponse ; VYRON vous prévient si vous êtes dans une autre fenêtre.
- **Un fichier qui exécute du code** se change sans question dans la copie. À la relecture, il n'est pas coché d'avance.
- **Où il existe** : sous Linux et macOS, quand le système a son mur. Ailleurs, sous Windows ou dans un conteneur de développement, il n'est pas proposé ; un réglage venu d'un autre ordinateur se comporte alors comme le niveau 3.
- **Ses limites sont celles de toute mission** : étapes, temps, jetons, fichiers, commandes. La place prise sur le disque n'est pas comptée.

## Les rôles
Sous la question, vous choisissez aussi à qui la mission est donnée. Comme un niveau, un rôle retire des droits et n'en donne jamais.

| Rôle | Ce qu'il fait | Ce qui est refusé | La preuve que VYRON rend |
|---|---|---|---|
| Général | ce que vous demandez | ce que refuse le niveau | les tests, comme pour toute mission |
| Architecture | dire comment faire un changement, fichier par fichier | changer un fichier, lancer un programme : il reste au niveau 1 | les fichiers cités qui n'existent pas, et ceux du plan dont il n'a pas regardé qui les utilise |
| Développement | changer le code, avec ses tests | ce que refuse le niveau | au moins un nouveau test vu réussir après son dernier changement |
| Débogage | trouver pourquoi quelque chose échoue, et le corriger | ce que refuse le niveau | les tests vus échouer, puis réussir une fois le code changé |
| Relecture | lire ce qui a changé, et dire ce qui peut casser | changer un fichier, lancer un programme : il reste au niveau 1 | les fichiers changés qu'il n'a pas lus en entier, et les endroits cités qui n'existent pas |
| Tests | écrire des tests | changer un autre fichier | les nouveaux tests vus réussir après son dernier changement |
| Sécurité | répondre à chaque alerte de Security Scanner | changer un fichier, lancer un programme : il reste au niveau 1 | les alertes restées sans réponse, et les endroits cités qui n'existent pas |
| Performance | rendre quelque chose plus rapide | ce que refuse le niveau | la même commande, mesurée cinq fois avant et cinq fois après son dernier changement, et les tests |
| Documentation | écrire des documents | changer un autre fichier, lancer un programme : il reste au niveau 2 | les fichiers cités et les liens qui n'existent pas |
| Version | préparer la prochaine version : son numéro, ses nouveautés | changer un autre fichier, lancer un programme : il reste au niveau 2 | les fichiers qui disent encore l'ancien numéro, et si un document parle du nouveau |

- **Tests travaille toujours dans une copie** au niveau 3. Une commande peut y changer n'importe quoi : seuls les fichiers de tests reviennent, et le reste est nommé.
- **Un fichier de tests** est reconnu à son nom ou à son dossier. Un test écrit au milieu d'un fichier de code, comme en Rust, n'en est pas un : cet agent les écrit dans `tests/`.
- **« Prouvé »** demande plus à Tests et à Développement : des tests qui réussissent sans qu'aucun soit nouveau ne prouvent rien de leur travail. Débogage doit avoir vu l'échec avant la correction : un test changé pour qu'il passe ne compte pas.
- **Chacun part de ce que VYRON sait déjà** : la forme du projet pour Architecture, les tests en échec pour Débogage, les alertes pour Sécurité, ce qui a changé pour Relecture, les documents pour Documentation, les commits depuis la dernière étiquette pour Version. Les lignes d'un fichier privé n'y sont pas.
- **Sécurité reçoit 30 endroits au plus**, les plus graves d'abord. VYRON dit combien il en reste.
- **Version ne publie jamais.** Une étiquette, un envoi ou un paquet se font par une commande, et il n'en lance aucune. Il ne change que les documents, les fichiers qui disent le numéro et ceux qu'un outil écrit d'après eux. Le reste, c'est vous qui le faites : la fiche le rappelle.
- **« Plus rapide »** veut dire que la mesure du milieu, après, est plus courte que la plus courte d'avant. Sinon l'écart peut venir du hasard, et le travail est montré comme non prouvé. Une commande plus lente aussi. Il faut au moins trois mesures en deux minutes.
- **Ce qui manque est d'abord dit à l'agent**, une fois, tant qu'il lui reste des étapes : un fichier du plan qu'il n'a pas regardé, une alerte sans réponse, un endroit qui n'existe pas, un nouveau test que personne n'a vu tourner. Ce que la fiche vous montre est jugé après.
- **Un document** est reconnu à son nom : Markdown et ses cousins, README, CHANGELOG, ou un texte dans `docs/`. Seul ce que la mission a écrit est vérifié : un lien déjà cassé avant n'est pas compté. Les liens vers Internet ne sont pas essayés.
- **Débogage n'a pas le débogueur** : il lit, lance les tests et les commandes que vous acceptez.
- **Le rôle vaut jusqu'à la fermeture de VYRON.** Une mission interrompue reprend avec le sien.

## Les dossiers donnés
Sans choix de votre part, une mission a tout le projet. Vous pouvez la limiter à certains dossiers, aux niveaux 2 et 3 : ailleurs, elle lit sans rien changer. Le choix est gardé pour chaque projet, sur votre ordinateur, jamais dans le projet : un dépôt ne peut pas l'élargir.

Le chemin comparé est le vrai : un lien dans un dossier donné ne mène pas dehors, et un dossier qui sort du projet ne donne rien.

## Dans le projet, ou dans une copie
Au niveau 4, c'est toujours une copie. Au niveau 3, vous choisissez où l'agent travaille. **Dans le projet**, chaque changement est écrit tout de suite, et s'annule. **Dans une copie**, il change les fichiers et lance les tests à côté ; à la fin, VYRON compare, et vous relisez : rien n'est écrit avant votre accord.

- **Ce que la copie n'a pas** : les fichiers privés, `.git`, ce que Git ignore, et ce qu'un outil peut refaire (un environnement Python, un cache marqué comme tel). La liste est montrée au début. Si les tests ont besoin de paquets, l'agent demande de les y installer.
- **Ce qui ne revient pas** : ces mêmes fichiers, et ce qu'une commande change hors des dossiers donnés. Chacun est nommé.
- **Un fichier que vous changez pendant ce temps** garde votre version, et VYRON le dit.
- **La copie est effacée à la fin.** Si VYRON se ferme avant, le travail de la mission est perdu, et VYRON le dit au retour ; la copie oubliée est effacée à la prochaine mission.
- **Si la copie est impossible** (projet trop grand, plus de place), la mission ne commence pas : elle ne passe jamais dans le projet à votre insu.

## Où c'est tenu
1. **Avant de demander.** Un changement refusé par le niveau ne vous est pas présenté.
2. **Au moment d'agir**, dans ce qui écrit et dans ce qui lance : un outil ajouté demain ne peut pas l'oublier.

Le modèle est aussi prévenu, et ne reçoit pas les outils qui ne lui serviraient à rien. Ce n'est qu'une politesse : ce n'est pas ce qui l'arrête.

## Ce que cela ne fait pas
- **Une commande que vous autorisez** peut changer n'importe quel fichier, même hors des dossiers donnés, et même hors de la copie si elle nomme un autre endroit. Sauf dans une copie sous Linux ou macOS : [un mur](../security/sandboxing.md) l'y garde.
- **Un agent externe** n'a pas ces niveaux : il travaille dans une copie, et vous relisez tout.
- **Une relecture complète n'est pas une promesse** : VYRON sait ce que l'agent a reçu, pas ce qu'il en a compris.
- **Le niveau ne change pas en route** : il vaut pour la mission entière. Arrêtez-la pour en choisir un autre.

## Ce qui empêche un retour en arrière
- `a_level_only_takes_away` : pour tout ce qui peut être voulu, aux trois premiers niveaux, la réponse est celle de la règle ou un refus.
- `the_last_level_answers_one_question` : le quatrième ne répond à votre place qu'à une question, et la réponse au reste est celle du troisième.
- `alone_it_asks_for_the_network_only`, `without_a_wall_it_is_not_alone` : une mission entière avec le vrai mur, où personne n'est là pour répondre.
- `each_level_keeps_its_promise` : aucun accord ne fait dépasser un niveau.
- `a_mission_that_advises_changes_nothing`, `a_mission_that_proposes_leaves_the_disk_alone`, `a_mission_that_acts_stays_in_its_folders` : un faux modèle essaie tout, et l'accord est toujours donné.
- `an_agent_keeps_to_its_work` : un rôle ne fait que refuser, quoi qu'il soit voulu.
- `those_that_answer_only_read`, `one_that_writes_tests_writes_nothing_else` : un faux modèle essaie de sortir de son rôle, et l'accord est toujours donné.
- `a_review_is_worth_what_it_was_shown`, `the_new_tests_are_counted_by_the_editor`, `a_plan_looks_at_what_it_would_change`, `one_that_develops_brings_a_test`, `one_that_repairs_saw_it_fail`, `each_alert_needs_its_answer` : la preuve vient de VYRON, pas des mots de l'agent.
- `a_link_does_not_widen_the_folders_given` : un lien n'ouvre rien.
- `a_mission_in_a_copy_leaves_the_project_as_it_is` : plusieurs fichiers changés, un paquet installé, les tests lancés, et pas un octet du projet ne bouge avant l'accord.
- `without_a_copy_nothing_starts`, `a_file_changed_meanwhile_stays_as_the_person_left_it`, `what_is_out_of_the_folders_stays_in_the_copy`, `what_a_tool_can_make_again_is_not_given_nor_taken` : ce que la copie laisse de côté.
- `the_folders_given_to_the_agent_are_not_widened` : une autre fenêtre, ou un VYRON plus ancien, ne rend pas tout le projet.
