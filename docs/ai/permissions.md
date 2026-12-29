# VYRON — qui peut faire quoi

*P1-07 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 29/12/2026. Le code : `crates/vyron-platform-core/src/permission.rs` (la règle), `crates/vyron-platform-core/tests/cases` (le tableau de cas), `crates/vyron-filesystem/src/door.rs` (la porte des fichiers).*

Une seule règle répond pour l'agent de VYRON, les agents d'autres programmes et les outils de VYRON : **permis**, **à demander** ou **refusé**, avec la raison. Votre accord répond à une question ; il ne lève jamais un refus.

## Le tableau

| Ce qui est voulu | Agent de VYRON | Agent externe | Outil de VYRON |
|---|---|---|---|
| Lire un fichier du projet | permis | permis, dans sa copie | permis |
| Lire un fichier privé (`.env`, une clé) | demandé | absent de sa copie ; son vrai chemin est demandé | permis, il reste ici |
| Lire hors du projet | refusé | demandé | refusé |
| Lire ou écrire dans `.git`, ou dans les copies de VYRON | refusé | refusé | refusé |
| Écrire un fichier, une copie gardée | permis | permis, après votre relecture | permis |
| Écrire un fichier privé, une copie gardée | permis | permis, après votre relecture | permis |
| Écrire un fichier qui lance du code | demandé ; proposé, il n'est pas coché | proposé, il n'est pas coché | permis |
| Écrire ou supprimer un fichier en lecture seule | refusé | refusé | refusé |
| Écrire ou supprimer sans copie possible | demandé | demandé | permis |
| Supprimer un fichier privé | demandé | permis, après votre relecture | permis |
| Lancer une commande, dossier approuvé | demandé | demandé | permis |
| Lancer une commande, dossier non approuvé | refusé | refusé | refusé |
| Donner un fichier privé à un modèle | demandé | refusé | demandé, sauf à un modèle de cet ordinateur |
| Aller sur le réseau | demandé | demandé | permis ; avec un fichier privé, un fichier d'ailleurs ou une variable du système, demandé |

## Ce qu'il faut savoir

- **En lecture seule** veut dire deux choses, et la réponse est la même : le fichier est protégé sur le disque, ou il est nommé par un motif de vos réglages (`files.read_only`, `*.lock` par exemple). Un fichier nouveau peut être créé sous un tel nom.
- **Les changements proposés sont écrits dans leur projet.** Si un autre est ouvert, VYRON le dit et propose d'ouvrir le bon.
- **Un niveau ou un métier retire des droits, il n'en ajoute jamais** : [les niveaux d'autonomie](autonomy-levels.md).
- **Une extension** suit ses permissions à elle, que vous lisez à l'installation. Même avec « Lire les fichiers du projet », elle ne lit ni un fichier privé, ni `.git`. Le texte de l'éditeur est une autre permission : si vous lancez sa commande sur un `.env` ouvert, elle le reçoit.
- **L'ancienne version d'un `.env`** remplacé par l'agent est gardée avec les autres copies, sur cet ordinateur, pour vous être rendue.

## Ce que la règle ne fait pas

- Elle ne retient pas un programme déjà lancé : une commande que vous acceptez a vos droits. [Le mur](../security/sandboxing.md) y répond, pour une mission dans une copie.
- Elle répond à ce qu'on lui demande. Trois essais cherchent les oublis : l'un lit le code, un autre joue chaque ligne du tableau avec de vrais fichiers, le dernier essaie chaque outil de l'agent sur un fichier privé.
