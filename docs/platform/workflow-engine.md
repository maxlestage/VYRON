# VYRON — les enchaînements

*P3-01 à P3-03 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 28/12/2026. Le code : `crates/vyron-workflow` (le fichier, son exécution et l'historique) et `crates/vyron-tools/src/workflows.rs` (la fenêtre).*

## Ce que cela change
Mise en forme, analyse, recherche de secrets, tests, construction : chacun se lançait à part, et c'était à vous de penser à tous. Un geste les lance maintenant dans l'ordre, et s'arrête au premier qui échoue ; ce qui n'attend personne avance en même temps. Le projet le décrit dans un fichier, que toute l'équipe partage.

## Le fichier
`vyron.workflow.toml`, à la racine du projet :

```toml
format = 1

[[workflow]]
id = "verify"
name = "Tout vérifier"

[[workflow.step]]
id = "secrets"
name = "Aucun secret dans les fichiers"
check = "secrets"

[[workflow.step]]
id = "tests"
task = "cargo: test"

[[workflow.step]]
id = "build"
run = "cargo build --release"
limit = "30m"

[[workflow.step]]
id = "notes"
run = "cargo doc --no-deps"
needs = ["secrets"]
```

Ici, `tests` et `notes` n'attendent que `secrets` : elles avancent en même temps, et `build` suit `tests`.

| Mot | Ce qu'il dit |
|---|---|
| `format` | la version de l'écriture : 1. Un fichier d'un format plus récent est refusé, et le dit |
| `id` | le nom court, unique : lettres sans accent, chiffres, `-` et `_` |
| `name` | le nom montré ; l'`id` sans lui |
| `run` | une commande, lancée à la racine du projet |
| `task` | une tâche du projet, par le nom que montre *Lancer une tâche…* |
| `check` | un contrôle de VYRON : `secrets`, ou `security` (les secrets et les problèmes graves). Rien n'est lancé, les fichiers de tests sont laissés de côté |
| `needs` | les étapes à finir avant. Sans lui, l'étape juste au-dessus ; avec `[]`, aucune |
| `when` | `passed` : si rien n'a échoué, c'est la règle sans lui. `failed` : si une étape qu'elle attend, de près ou de loin, n'a pas réussi. `always` : dans tous les cas |
| `on` | les systèmes où elle se lance : `linux`, `macos`, `windows`. Ailleurs, elle est laissée de côté |
| `limit` | le temps le plus long d'un essai de sa commande : `30s`, `10m`, `2h` ; un jour au plus |
| `tries` | combien d'essais au plus, de 1 à 10 |
| `at_once` | dans l'enchaînement : combien d'étapes en même temps, de 1 à 16. Sans lui, quatre, ou moins sur un petit ordinateur |

Une étape porte `run`, `task` ou `check`, un seul des trois. Un fichier tient au plus cent enchaînements de cent étapes.

## Refusé avant de commencer
Le fichier est lu en entier d'abord. **Toutes** ses erreurs sont montrées, chacune avec sa ligne, et rien ne se lance : un mot inconnu (un `needs` mal écrit changerait l'ordre sans le dire), une étape sans travail ou avec deux, un nom donné deux fois, une tâche ou un contrôle qui n'existe pas, une valeur qui ne convient pas, un délai sur un contrôle, une étape qui attend un échec sans attendre d'étape, et des étapes qui s'attendent l'une l'autre, montrées dans l'ordre où elles tournent.

## Une exécution
- Une étape part dès que celles qu'elle attend sont finies ; celles qui n'attendent personne avancent ensemble.
- **Après un premier échec, rien de nouveau ne part**, sauf ce qui le demande (`when`). Ce qui tournait déjà va à son terme : ce qu'il dit vaut la peine d'être lu. Le reste est dit « pas lancé ».
- **Arrêter arrête tout** : chaque commande en cours s'arrête avec ce qu'elle a lancé, et plus rien ne part, même `when = "always"`.
- Une commande qui dépasse son délai s'arrête de même, et le dit.
- Un nouvel essai attend une seconde, puis deux, quatre… trente-deux au plus. Il ne sert qu'à une commande en échec ou trop longue ; ce que vous arrêtez n'est jamais relancé.
- Une étape laissée de côté (un autre système, aucun échec) n'empêche pas les suivantes.
- Une commande passe par [le lancement unique](../architecture/runs.md) : elle finit toujours, et on sait comment. Une fin inconnue n'est jamais une réussite.
- Un contrôle qui n'a pas pu lire tous les fichiers ne dit pas « réussi ».
- **Ce qui se lance est ce que vous avez vu.** Si le fichier a changé depuis, la fenêtre montre le nouveau et attend un second clic.
- **La confiance** : rien ne part d'un dossier que vous n'avez pas approuvé.
- Un enchaînement continue pendant un court passage dans un autre projet, comme Build Flow : trente minutes au plus. Une commande de l'agent attend qu'il ait fini.

## Reprendre, et retrouver
- Chaque étape partie ou finie est notée aussitôt [sur le disque](../architecture/storage-architecture.md), avant que la suivante parte.
- **VYRON fermé ou tué au milieu** : à l'ouverture suivante, la fenêtre dit à quelle étape et propose *Reprendre*. Ce qui était fini n'est pas refait ; une étape coupée repart de son début. Il en va de même de ce que vous avez arrêté vous-même.
- **Reprendre n'est offert que pour les mêmes étapes** : si elles ont changé dans le fichier, il faut relancer. Si un autre fichier du projet a changé depuis, VYRON le nomme, car ce qui était « réussi » ne l'est peut-être plus. C'est à vous de choisir.
- *Historique* garde les cinquante dernières exécutions du projet, avec les dernières lignes de chaque étape.
- **Une limite** : une commande en cours quand VYRON est tué n'est pas toujours arrêtée avec lui. Le plus souvent, elle finit en écrivant dans une sortie fermée ; une commande muette peut tourner encore quand vous reprenez.

## VYRON se construit ainsi
Le dépôt a son propre `vyron.workflow.toml` : mise en forme, analyse, secrets, tests, tests des scripts, programme. Sans la fenêtre :

```sh
cargo run -p vyron-workflow --example run -- .
```

## Ce qui n'y est pas encore
- Donner une clé à une étape, et demander un accord en chemin : P3-04. Une étape reçoit aujourd'hui les mêmes variables que VYRON.
- Partir tout seul : P3-05. Rien ne se lance sans un clic.
