# VYRON — suivre et relancer la CI d'un serveur

*P3-20 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 28/12/2026. Le code : `crates/vyron-forge/src/runs.rs` (le connecteur) et `runs/` (un fichier par service), `crates/vyron-understand/src/pipeline/log.rs` (lire un journal), `crates/vyron-tools/src/pipeline/` (la fenêtre), `crates/vyron-panel/src/servers.rs` (quel serveur, quel compte).*

## Ce que cela change
*Visual Pipeline* dessinait la CI, et montrait la dernière exécution sur GitHub seulement. Elle montre maintenant les vingt dernières, sur GitHub, GitLab, Gitea et Forgejo, serveurs d'entreprise compris : de la branche ouverte, ou de toutes. Le journal d'un job se lit dans la fenêtre, d'erreur en erreur, avec les lignes du projet en cause. Une exécution se relance sans quitter VYRON.

## Le serveur et le compte
L'adresse `origin` de Git dit le serveur et le projet. Le compte est celui de *Ouvrir un projet en ligne* : rien de nouveau à relier. Un projet public se suit sans compte, sauf là où le serveur en demande un ; pour github.com, `GH_TOKEN` ou `GITHUB_TOKEN` sert aussi, s'il existe. Un serveur qu'aucun compte ne fait connaître n'est pas interrogé : la fenêtre propose de le relier. Rien n'est demandé tant que le dossier n'est pas approuvé.

## Lire
- **Quand** : à l'ouverture, au bouton *Relire*, puis toutes les 30 secondes tant qu'une exécution est en cours et que la fenêtre est ouverte ; toutes les 150 secondes sans compte, car GitHub compte les questions.
- **Le journal** : sans les couleurs, les dates et les marques du service. Ses quatre derniers mégaoctets au plus ; la fenêtre le dit quand le début manque. Il s'ouvre en entier dans l'éditeur, ou se copie.
- **Les lignes en cause** : celles que désigne un compilateur, avec les mêmes règles que [Build Center](../guides/fr/run-and-debug.md), et celles où s'est arrêté un test de Rust ou de Python. Le dossier du projet sur la machine du service est remplacé par le vôtre, et seul un fichier qui existe chez vous est proposé.

## Relancer
Il faut un compte, puis votre accord : la question nomme l'exécution et le serveur. La demande part une seule fois ; en cas de doute, VYRON relit au lieu de redemander.

| Service | Ce qui se relance | Droit du jeton |
| --- | --- | --- |
| GitHub | les jobs en échec, ou tout | *Actions: Read and write* |
| GitLab | les jobs en échec | `api` |
| Gitea | les jobs en échec, ou tout | `write:repository` |
| Forgejo | tout | `write:repository` |

## Le connecteur
`Connector` est la façon commune de parler à un service : lister les exécutions, leurs jobs, lire un journal, dire ce qui peut être relancé, relancer. La fenêtre ne connaît que lui. Un service de plus est un fichier de plus dans `runs/`, qui passe la même série d'essais que les autres (`crates/vyron-forge/tests/runs.rs`). C'est cette forme que les extensions pourront reprendre en P4-02.

## Ce qui n'est pas fait
- Bitbucket et Azure DevOps ne sont pas suivis : la fenêtre le dit.
- GitHub ne donne pas le journal d'un job encore en cours. Forgejo ne dit pas les durées.
- Relancer n'a été essayé que sur de faux serveurs. La lecture l'a été sur github.com, gitlab.com et code.forgejo.org, sans compte.
