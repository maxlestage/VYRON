# VYRON — les enchaînements

*P3-01 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-workflow` (le fichier et son exécution) et `crates/vyron-tools/src/workflows.rs` (la fenêtre).*

## Ce que cela change
Mise en forme, analyse, recherche de secrets, tests, construction : chacun se lançait à part, et c'était à vous de penser à tous. Un geste les lance maintenant dans l'ordre, et s'arrête au premier qui échoue. Le projet le décrit dans un fichier, que toute l'équipe partage.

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
needs = ["tests"]
```

| Mot | Ce qu'il dit |
|---|---|
| `format` | la version de l'écriture : 1. Un fichier d'un format plus récent est refusé, et le dit |
| `id` | le nom court, unique : lettres sans accent, chiffres, `-` et `_` |
| `name` | le nom montré ; l'`id` sans lui |
| `run` | une commande, lancée à la racine du projet |
| `task` | une tâche du projet, par le nom que montre *Lancer une tâche…* |
| `check` | un contrôle de VYRON : `secrets`, ou `security` (les secrets et les problèmes graves). Rien n'est lancé, les fichiers de tests sont laissés de côté |
| `needs` | les étapes à réussir avant. Sans lui, l'étape juste au-dessus ; avec `[]`, aucune |

Une étape porte `run`, `task` ou `check`, un seul des trois. Un fichier tient au plus cent enchaînements de cent étapes.

## Refusé avant de commencer
Le fichier est lu en entier d'abord. **Toutes** ses erreurs sont montrées, chacune avec sa ligne, et rien ne se lance : un mot inconnu (un `needs` mal écrit changerait l'ordre sans le dire), une étape sans travail ou avec deux, un nom donné deux fois, une tâche ou un contrôle qui n'existe pas, et des étapes qui s'attendent l'une l'autre, montrées dans l'ordre où elles tournent.

## Une exécution
- Les étapes passent une par une, chacune après celles qu'elle attend. La première qui ne réussit pas arrête le reste, dit « pas lancé ».
- Une commande passe par [le lancement unique](../architecture/runs.md) : elle finit toujours, et on sait comment. Une fin inconnue n'est jamais une réussite.
- Un contrôle qui n'a pas pu lire tous les fichiers ne dit pas « réussi ».
- **Ce qui se lance est ce que vous avez vu.** Si le fichier a changé depuis, la fenêtre montre le nouveau et attend un second clic.
- **La confiance** : rien ne part d'un dossier que vous n'avez pas approuvé.
- Un enchaînement continue pendant un court passage dans un autre projet, comme Build Flow : trente minutes au plus. Une commande de l'agent attend qu'il ait fini.

## VYRON se construit ainsi
Le dépôt a son propre `vyron.workflow.toml` : mise en forme, analyse, secrets, tests, tests des scripts, programme. Sans la fenêtre :

```sh
cargo run -p vyron-workflow --example run -- .
```

## Ce qui n'y est pas encore
- Étapes en parallèle, conditions, délais et nouveaux essais : P3-02.
- Reprendre après une fermeture, et garder l'historique : P3-03. Une exécution s'oublie quand vous fermez VYRON.
- Donner une clé à une étape, et demander un accord en chemin : P3-04. Une étape reçoit aujourd'hui les mêmes variables que VYRON.
- Partir tout seul : P3-05. Rien ne se lance sans un clic.
