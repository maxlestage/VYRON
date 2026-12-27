# VYRON — les niveaux d'autonomie de l'agent

*P2-08 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-platform-core/src/permission.rs` (la règle), `crates/vyron-agent/src/rule.rs` et `tools.rs` (où elle arrête), `crates/vyron-panels/src/mission.rs` (où vous choisissez).*

## La règle
**Un niveau retire des droits ; il n'en donne jamais.** Ce que l'agent peut faire est décidé par une seule règle, la même pour tous les outils. Le niveau passe après elle : il répond comme elle, ou il refuse. Monter de niveau ne peut donc pas ouvrir un fichier que la règle ferme, ni supprimer une question qu'elle pose.

## Les niveaux
| Niveau | Ce que fait l'agent seul | Ce qui est refusé, quoi qu'il essaie |
|---|---|---|
| 1. Elle conseille | lire, chercher, expliquer | changer un fichier, lancer un programme |
| 2. Elle propose | la même chose, et préparer des changements | écrire sur le disque, lancer un programme |
| 3. Elle agit | changer les fichiers des dossiers que vous lui donnez | changer un fichier ailleurs |
| 4. Elle travaille seule | — | pas encore ouvert : il lui faut une copie et un vrai mur (P2-09 à P2-12) |
| 5. Plusieurs agents | — | pas encore ouvert : P2-18 |

Au niveau 3, une commande, un fichier privé et un fichier qui exécute du code demandent encore votre accord, un par un.

## Les dossiers donnés
Sans choix de votre part, une mission a tout le projet. Vous pouvez la limiter à certains dossiers, aux niveaux 2 et 3 : ailleurs, elle lit sans rien changer. Le choix est gardé pour chaque projet, sur votre ordinateur, jamais dans le projet : un dépôt ne peut pas l'élargir.

Le chemin comparé est le vrai : un lien dans un dossier donné ne mène pas dehors, et un dossier qui sort du projet ne donne rien.

## Où c'est tenu
1. **Avant de demander.** Un changement refusé par le niveau ne vous est pas présenté.
2. **Au moment d'agir**, dans ce qui écrit et dans ce qui lance : un outil ajouté demain ne peut pas l'oublier.

Le modèle est aussi prévenu, et ne reçoit pas les outils qui ne lui serviraient à rien. Ce n'est qu'une politesse : ce n'est pas ce qui l'arrête.

## Ce que cela ne fait pas
- **Une commande que vous autorisez** peut changer n'importe quel fichier, même hors des dossiers donnés. La copie (P2-09) puis le mur (P2-10 à P2-12) sont là pour cela.
- **Un agent externe** n'a pas ces niveaux : il travaille dans une copie, et vous relisez tout.
- **Le niveau ne change pas en route** : il vaut pour la mission entière. Arrêtez-la pour en choisir un autre.

## Ce qui empêche un retour en arrière
- `a_level_only_takes_away` : pour tout ce qui peut être voulu, à chaque niveau, la réponse est celle de la règle ou un refus.
- `each_level_keeps_its_promise` : aucun accord ne fait dépasser un niveau.
- `a_mission_that_advises_changes_nothing`, `a_mission_that_proposes_leaves_the_disk_alone`, `a_mission_that_acts_stays_in_its_folders` : un faux modèle essaie tout, et l'accord est toujours donné.
- `a_link_does_not_widen_the_folders_given` : un lien n'ouvre rien.
- `the_folders_given_to_the_agent_are_not_widened` : une autre fenêtre, ou un VYRON plus ancien, ne rend pas tout le projet.
