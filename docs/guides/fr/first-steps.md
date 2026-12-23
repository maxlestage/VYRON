# Premiers pas

[English](../en/first-steps.md) · **Français** · [Español](../es/first-steps.md) · [Tous les guides](../../../README.fr.md#guides)

## Ouvrir un projet

L'écran d'accueil ouvre un dossier, un fichier ou un nouveau fichier, et liste les dossiers récents. Vous pouvez aussi déposer un dossier ou des fichiers sur la fenêtre. *Fichier › Ouvrir récent…* (`Ctrl+Maj+Alt+O`) retrouve un dossier ou l'un des 20 derniers fichiers.

Au lancement suivant, vous reprenez là où vous en étiez : le dossier, ses onglets, chaque curseur, l'éditeur divisé et les terminaux. *Reprendre là où vous en étiez*, dans les préférences, le désactive.

Un dossier jamais ouvert dans VYRON s'ouvre en **mode restreint** : vous lisez et modifiez ses fichiers, mais rien de ce qu'il contient ne s'exécute (ni Git, ni les serveurs de langage, ni ses tâches, ses tests, ses compilations ou ses notebooks, ni le débogueur, ni Neovim, ni une commande de l'agent), car un dépôt piégé peut lancer un programme dès qu'on regarde son état.

Test Radar, Build Flow, Performance Observatory, Code Playground, l'aperçu web en direct et les studios attendent aussi, et le disent. Le terminal reste à vous : ce que vous y tapez s'exécute. Le bandeau de l'explorateur l'explique ; *Faire confiance à ce dossier* démarre tout et s'en souvient, pour lui et ce qu'il contient. Les dossiers que vous aviez ouverts avant cette version restent approuvés, mais un projet utilisé seulement grâce à la confiance donnée à un dossier qui en regroupe plusieurs vous la demande une fois pour lui-même.

Un dossier qui regroupe des projets (`~/dev`, votre dossier personnel, un disque) ne répond pas pour eux : même s'il est approuvé, chaque projet qui s'y trouve demande votre confiance la première fois que vous l'ouvrez. Tant qu'un tel dossier est ouvert, un fichier d'un projet pas encore approuvé se lit et se modifie, mais rien de ce projet ne s'exécute. Un projet, lui, répond pour tout ce qu'il contient, sous-modules et paquets compris : on le reconnaît à son dépôt, ou au fichier que cherchent ses outils (`Cargo.toml`, `package.json`, `Makefile`, `*.sln`…).

## Trois touches à retenir

- `Ctrl+Maj+P` : la palette de commandes. Toutes les commandes y sont, les 8 dernières utilisées en tête.
- `Ctrl+P` : aller à un fichier par quelques lettres de son nom.
- `F1` : le guide intégré à VYRON, sujet par sujet, avec un bouton *Essayer* sur chaque ligne.

Sous macOS, `Cmd` remplace `Ctrl`.

## Fichiers et onglets

- L'explorateur (`Ctrl+Maj+E`) crée, renomme, déplace (en glissant), copie et supprime les fichiers ; un clic droit montre tout.
- Un clic ouvre un fichier dans un onglet d'aperçu (son nom en italique), que le suivant remplace ; un double clic ou une modification le garde.
- `Ctrl+Tab` revient à l'onglet utilisé juste avant ; `Alt+1`…`Alt+9` montrent un onglet par sa place.
- `Ctrl+Maj+T` rouvre le dernier onglet fermé, à sa place ; *Rouvrir un onglet fermé…* les liste.
- Un clic droit sur un onglet l'épingle, ou ferme les autres, ceux de droite, ceux enregistrés.

## Enregistrer

`Ctrl+S` enregistre ; VYRON ne laisse jamais un demi-fichier sur le disque. *Fichier › Enregistrement automatique* enregistre un instant après la dernière modification. Si VYRON se ferme avec des modifications non enregistrées, elles reviennent au lancement suivant, toujours non enregistrées.

## Ensuite

- [Éditer le code](edit.md) et [vous repérer](find.md) dans un projet.
- [Réglages, thèmes et confort](settings.md).
