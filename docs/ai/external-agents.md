# VYRON : les agents externes essayés

*Quels agents, faits par d'autres, ont mené une mission entière dans VYRON, et ce qu'on a vu (P0-11). Le mode d'emploi est dans [le guide](../guides/fr/ai.md#travailler-avec-un-agent-externe).*

VYRON n'installe aucun agent. Quand l'un de ceux-ci est sur l'ordinateur, le formulaire *Ajouter un agent…* propose de le remplir : son programme et ses arguments, comme sa notice les donne. Les autres se tapent à la main.

| Agent | Essayé | Ses arguments | Ce qu'il faut savoir |
|---|---|---|---|
| [OpenCode](https://opencode.ai/docs/acp/) | 1.19.6, Linux, 29/12/2026 | `acp` | Il a ses propres comptes : `opencode auth login`. Son mode *build* demande avant d'agir si ses permissions disent `ask` |
| [Gemini CLI](https://geminicli.com/docs/cli/acp-mode/) | 0.74.1, Linux, 29/12/2026 | `--acp`, `--skip-trust` | Sa clé est dans `GEMINI_API_KEY`. Son mode *Default* demande avant d'agir |

## L'essai

Les programmes sont ceux que leurs auteurs publient. Leur modèle était imité, sur le même ordinateur : aucun compte, aucune clé. Chacun a lu un fichier dans la copie, l'a changé, a demandé l'accord pour lancer les tests, les a lancés, puis a rendu son travail à relire ; VYRON l'a écrit après l'accord. Chacun avait les douze outils que VYRON prête.

Il reste à le faire avec de vrais modèles, et sous Windows et macOS.

## Ce qu'on a vu

- **Gemini CLI n'avait pas les outils de VYRON.** Il a ses propres dossiers de confiance, et la copie lui est inconnue : il n'y ouvre aucun serveur d'outils. `--skip-trust` lève cela pour la mission. Le projet, lui, a déjà votre confiance dans VYRON.
- **OpenCode peut rester bloqué** après votre accord, quand vous mettez une dizaine de secondes à répondre : trois essais sur cinq, de la même façon sans VYRON. Arrêtez-le et relancez la demande ; ce qu'il avait changé dans la copie vous est quand même proposé.
- **Le nom des fichiers** venait avec tout le chemin de la copie, et remplissait la ligne : VYRON l'écrit depuis la racine du projet.
