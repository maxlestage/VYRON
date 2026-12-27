# Les outils du quotidien

[English](../en/everyday-tools.md) · **Français** · [Español](../es/everyday-tools.md) · [Tous les guides](../../../README.fr.md#guides)

Ils sont tous dans le menu *Outils* et la palette.

| Outil | Touche | Pour |
| --- | --- | --- |
| Regex Lab | | essayer une expression régulière sur votre texte, la lire en mots, la copier pour Rust, JavaScript ou Python |
| Data Viewer | `Ctrl+Alt+D` | un fichier CSV, TSV ou JSON en tableau, avec les statistiques de chaque colonne |
| Log Lens | `Ctrl+Alt+L` | un journal par niveau et par heure, messages semblables regroupés, suivi à mesure qu'il grandit |
| Env Inspector | `Ctrl+Alt+V` | les fichiers `.env` côte à côte avec les variables que lit le code |
| Code Playground | `Ctrl+Alt+X` | exécuter un bout de code sans projet |
| Color Studio | `Ctrl+Alt+C` | toutes les couleurs du projet, leur contraste, les quasi-jumelles |
| Unicode Guard | `Ctrl+Alt+I` | les caractères qui ne sont pas ce qu'ils paraissent |
| Port Monitor | | quel programme écoute sur quel port, et les conflits |

## Les requêtes HTTP

Un fichier `.http` ou `.rest` a une pastille **Envoyer** sur chaque requête (ou `Ctrl+Alt+Entrée`). La réponse s'affiche dans l'onglet *HTTP* du panneau du bas. Les variables (`{{host}}`), les environnements (`http-client.env.json`) et la réponse d'une autre requête (`{{login.response.body.$.token}}`) sont remplis. Une variable de votre système (`{{$processEnv TOKEN}}`) n'est envoyée qu'après votre accord : la requête vous est d'abord montrée, avec sa destination.

Il en va de même d'une requête qui envoie un fichier (`< ./fichier`) privé, comme un `.env` ou une clé, ou un fichier extérieur au projet : votre accord vaut pour ce fichier et ce serveur, jusqu'à ce que vous quittiez le projet.

## Jeux et modèles

- *Game Studio* reconnaît Godot, Bevy, macroquad, LÖVE, Phaser, Pygame, Unity ou Unreal, lance le jeu, montre les scènes et les ressources, et écrit un petit jeu pour démarrer.
- *Model Studio* lit un fichier de modèle sans l'exécuter (et dit si un pickle contient du code dangereux), calcule la mémoire qu'il faut à un modèle, vérifie un jeu de données et lit des courbes d'entraînement.

## Les bases de données

Voir [Bases de données](databases.md).
