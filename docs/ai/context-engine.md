# VYRON — choisir ce que l'IA reçoit

*P2-01 à P2-03 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-agent/src/context.rs` (le choix), `index.rs` (où chaque nom est défini), `semantic.rs` (la recherche par le sens). L'envoi : [comment VYRON parle à un modèle](ai-architecture.md).*

## Le problème
Un modèle prend une quantité limitée de texte. Coupé à la fin, `Cargo.lock` prenait la place de votre code, et personne ne le savait. Et sans les fonctions que vos lignes utilisent, le modèle les devine.

## Les morceaux
Un morceau (`Piece`) a une origine, une raison (`Why`) et un texte. Ce que VYRON en dit (`Sent`) compte ses lignes : celles parties, et toutes.

| Raison | D'où il vient |
|---|---|
| `Around` | le code autour des lignes |
| `Joined` | ce que vous avez joint, ou nommé avec `@` |
| `Used` | la définition d'une fonction ou d'un type que vos lignes utilisent |
| `Reported` | un problème signalé dans ces lignes |
| `Remembered`, `Rules` | les notes de l'équipe sur le fichier, les règles du projet |
| `Changed`, `Generated` | un fichier que vous avez changé, ou qu'un outil a écrit |
| `Private` | un fichier privé : son nom seul |

## La place
`room` retire de la limite du modèle ce que la demande dit déjà.

- **À côté de vos lignes** (`beside`) : 12 000 lettres au plus, 4 000 pour la complétion. Chaque morceau part une fois ; un morceau coupé le dit au modèle, et à vous.
- **Des changements** (`choose`) : les petits fichiers partent entiers, les grands se partagent le reste, ceux d'un outil viennent en dernier. Les fichiers laissés sont nommés.

## Ce que vos lignes utilisent
`used` relève les noms appelés, les types et les constantes, puis demande à l'index quels fichiers les définissent.

- **Un nom défini une seule fois passe d'abord** : 16 définitions au plus, de 40 lignes au plus.
- **Un nom défini deux fois** complète jusqu'à 8 : une des deux, au moins, n'est pas la bonne. Trois fois, il ne part pas.
- **Un fichier ouvert et pas encore enregistré** compte tel qu'il est dans l'éditeur. **Un fichier privé** ne donne rien.
- **L'index ne répond jamais du code** : il dit quels fichiers lire. Faux ou abîmé, il trouve moins, jamais autre chose, et se refait seul.

## L'ancien contexte et le nouveau, sur les mêmes demandes
Chaque demande porte sur une fonction. On compte, parmi les définitions qu'elle utilise et qui n'existent qu'à un endroit, celles que le modèle reçoit. L'ancien contexte était le fichier autour.

| Projet | Demandes | Définitions utilisées | Avant | Maintenant |
|---|---|---|---|---|
| VYRON (Rust) | 316 | 697 | 150 | 697 |
| Le réseau de Go | 315 | 717 | 183 | 717 |
| Python, bibliothèques du système | 197 | 335 | 110 | 334 |
| Le site de VYRON (Rythme) | 135 | 250 | 222 | 250 |

Ce sont 40 à 62 lignes de plus par demande dans les trois premiers, et 7 dans le site. Cette comparaison a aussi corrigé un défaut : les noms ambigus prenaient la place des autres, et sur VYRON 596 définitions partaient au lieu de 697.

Pour la refaire : `cargo run --release -p vyron-agent --example contexts <dossier>`. Elle a deux limites : elle ne compte que les noms que VYRON sait relever (un appel, un type), et elle dit ce que le modèle reçoit, pas la qualité de sa réponse.

## La même demande, le même contexte
Le choix ne dépend ni de l'heure, ni du hasard, ni de l'ordre des fichiers sur le disque. `the_same_question_gives_the_same_context` pose douze fois la même demande, avec un index neuf à chaque fois. Deux exceptions, voulues : la complétion n'attend pas un index qui n'est pas prêt, et ce que l'agent demande à lire dépend du modèle.

## La recherche par le sens
Elle est en option : il faut choisir un modèle pour elle, et le code va alors chez lui, sans ses secrets ni ses fichiers privés. Le projet est coupé en extraits de 40 lignes, 100 000 au plus. Un extrait déjà lu n'est jamais renvoyé.

## Ce qui n'y est pas encore
- Les noms se lisent dans le texte, sans comprendre le langage : la méthode d'un objet inconnu n'est pas suivie.
- Les tests d'une fonction et ceux qui l'appellent ne partent pas d'eux-mêmes ; l'agent sait les demander.
- La recherche du texte relit les fichiers : dans un projet de plus de 50 000 fichiers, elle dépasse un peu l'objectif (P2-03).
