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

La police de l'éditeur (`appearance.editor_font`), la hauteur des lignes, les règles verticales, les numéros relatifs, la forme du curseur et la minicarte sont aussi dans les préférences. `Ctrl+molette` agrandit le texte de l'éditeur.

## Le confort

- VYRON propose une pause toutes les 50 minutes, et toutes les 20 minutes de regarder au loin 20 secondes (*Préférences › Confort*).
- `Ctrl+Alt+Z` ne laisse que le code.
- Un travail long se termine, ou un agent attend votre réponse, pendant que vous êtes dans une autre fenêtre : VYRON vous prévient par la barre des tâches ou le Dock et par son titre, et sous Linux par une notification. Elle ne porte que le nom du projet. *Préférences › Confort › Me prévenir quand je suis ailleurs* (`comfort.call_back`) l'arrête.
- **Contraste** est le thème au contraste le plus fort ; **Prisme** garde les couleurs distinctes pour les yeux daltoniens.
- *Préférences › Apparence › Réduire les animations* (`appearance.reduce_motion`) met tout de suite à sa place ce qui bouge : panneaux, défilement, curseur.
- `Tab` passe d'un bouton à l'autre : un contour montre où est le clavier, et la page défile jusqu'à lui. `Entrée` appuie dessus. Dans l'éditeur et le terminal, `Tab` écrit : `Ctrl+F6` en sort, et passe d'une zone de la fenêtre à la suivante ; `Ctrl+Maj+F6` revient.
- Un lecteur d'écran lit le texte de l'éditeur, la ligne du curseur et ce qui est sélectionné, et peut déplacer le curseur. Dans un long fichier, il reçoit les lignes autour du curseur.

## Les raccourcis

*Aide › Tous les raccourcis clavier* les liste tous, à chercher par nom ou par touche. Les préférences les changent, ou la table `[keybindings]` de `config.toml` : `"editor.rename" = "Mod+R"` (`Mod` vaut `Cmd` sous macOS, `Ctrl` ailleurs).
