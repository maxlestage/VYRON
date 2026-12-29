# Réglages, thèmes et confort

[English](../en/settings.md) · **Français** · [Español](../es/settings.md) · [Tous les guides](../../../README.fr.md#guides)

## Les réglages

`Ctrl+,` ouvre les préférences, avec une recherche ; chaque réglage montre sa clé. Tout est aussi dans `config.toml`, qui ne garde que ce qui diffère des valeurs par défaut : supprimez-le pour les retrouver toutes. Un projet peut avoir les siens dans `.vyron/settings.toml`, mais il ne choisit jamais les programmes que VYRON lance, où l'assistant envoie le code, les raccourcis clavier ni les mises à jour.

Ce que VYRON ne connaît pas dans `config.toml`, comme un réglage d'une version plus récente, y reste quand vous en changez un autre. Vos commentaires aussi : seules les lignes des réglages changés sont réécrites.

Les fichiers `.editorconfig` sont suivis, avant les préférences.

## La langue

L'interface parle français, anglais et espagnol : un clic sur la langue dans la barre d'état ou l'écran d'accueil.

## Les thèmes

35 thèmes, sombres et clairs, choisis depuis l'écran d'accueil ou les préférences : ceux de VYRON, Ayu et Dracula. Chacun peut changer n'importe laquelle de ses 37 couleurs de code dans sa table `[syntax]`. Un test vérifie que chaque couleur se lit sur son fond.

VYRON peut suivre le thème clair ou sombre du système : *Préférences › Apparence › Suivre le système* (`appearance.follow_system`). Vous gardez alors un thème pour chacun. Choisir un thème de l'autre sorte arrête de suivre. Sous Linux, c'est le bureau qui répond ; s'il ne dit rien, le thème choisi reste.

Le terminal peut porter un autre thème que VYRON : le pot de peinture de sa barre ouvre une galerie de 33 palettes connues (Dracula, Nord, Catppuccin, Solarized…) et de tous les thèmes de VYRON, les vôtres compris. Le choix s'applique tout de suite aux terminaux ouverts ; *Comme VYRON* revient en arrière (`terminal.theme`). Un texte qui se confondrait avec son fond, comme le début de certaines invites sur un thème clair, est rendu lisible.

La police de l'éditeur (`appearance.editor_font`), la hauteur des lignes, les règles verticales, les numéros relatifs, la forme du curseur et la minicarte sont aussi dans les préférences. `Ctrl+molette` agrandit le texte de l'éditeur.

## Le confort

- VYRON propose une pause toutes les 50 minutes, et toutes les 20 minutes de regarder au loin 20 secondes (*Préférences › Confort*).
- `Ctrl+Alt+Z` ne laisse que le code.
- Un travail long se termine, ou un agent attend votre réponse, pendant que vous êtes dans une autre fenêtre : VYRON vous prévient par la barre des tâches ou le Dock par son titre, et par une notification. Elle ne porte que le nom du projet, et disparaît à votre retour ; macOS, lui, la garde dans sa liste et la signe « Éditeur de script », car VYRON n'a pas encore la signature d'Apple. *Préférences › Confort › Me prévenir quand je suis ailleurs* (`comfort.call_back`) l'arrête.
- **Contraste** est le thème au contraste le plus fort ; **Prisme** garde les couleurs distinctes pour les yeux daltoniens.
- *Préférences › Apparence › Réduire les animations* (`appearance.reduce_motion`) met tout de suite à sa place ce qui bouge : panneaux, défilement, curseur.
- `Tab` passe d'un bouton à l'autre : un contour montre où est le clavier, et la page défile jusqu'à lui. `Entrée` appuie dessus. Dans l'éditeur et le terminal, `Tab` écrit : `Ctrl+F6` en sort, et passe d'une zone de la fenêtre à la suivante ; `Ctrl+Maj+F6` revient.
- Un lecteur d'écran lit le texte de l'éditeur, la ligne du curseur et ce qui est sélectionné, et peut déplacer le curseur. Dans un long fichier, il reçoit les lignes autour du curseur.

## Les raccourcis

*Aide › Tous les raccourcis clavier* les liste tous, à chercher par nom ou par touche. Les préférences les changent, ou la table `[keybindings]` de `config.toml` : `"editor.rename" = "Mod+R"` (`Mod` vaut `Cmd` sous macOS, `Ctrl` ailleurs).

## Vos commandes

Ce que vous refaites souvent devient une commande à vous, avec un nom et, si vous voulez, un raccourci. *Édition › Vos commandes* les montre, les crée et les change ; vous n'avez aucun fichier à écrire.

- Les étapes se font l'une après l'autre : une commande de VYRON ou d'une extension, une tâche du projet, des touches, un texte. Par exemple : mettre en forme, enregistrer, lancer les tests.
- Une macro enregistrée devient une commande : *Édition › Garder la macro comme commande* ouvre ses étapes, à relire avant de les garder.
- Elle se lance par son raccourci, par la palette ou par la fenêtre. La barre d'état dit ce qu'elle attend ; un clic l'arrête.
- Une étape qui échoue arrête la suite, et VYRON dit laquelle et pourquoi. Il attend la fin d'une mise en forme, d'un enregistrement, d'une tâche ou d'une extension ; les autres travaux continuent de leur côté.
- Une étape qui ouvre une fenêtre ou une question arrête la suite aussi : c'est à vous de répondre. Une tâche ne se lance que dans un dossier de confiance.
- Vos commandes restent dans vos réglages : un projet ne peut pas en ajouter.
