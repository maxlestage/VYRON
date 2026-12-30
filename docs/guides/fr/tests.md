# Les tests

[English](../en/tests.md) · **Français** · [Español](../es/tests.md) · [Tous les guides](../../../README.fr.md#guides)

## Lancer

*Comprendre › Test Radar* (`Ctrl+Alt+Q`) lance les tests et garde leur histoire : le test qui vient de casser, les instables, les plus lents. Il se sert de l'outil de votre projet, et lit ce qu'il écrit ou son rapport : `cargo test`, `rythme test`, `facile test`, `go test`, pytest ou `unittest`, Jest, Vitest, Mocha, Node, Bun, bats, Maven, Gradle, .NET, PHPUnit, RSpec, Minitest, Swift, Dart, Mix, Zig, CTest et Playwright.

*Lancer ce test seul* n'exécute que le test choisi ; *Relancer les échecs*, seulement ceux qui ont échoué. Les chiffres du haut restent ceux de tous les tests. Un bouton absent veut dire que l'outil ne sait pas désigner ce test : c'est le cas de Zig. Un test à plusieurs valeurs repart avec toutes ses valeurs.

Les tests que vous y lancez reçoivent vos variables, clés comprises ; ceux que lance l'agent ne reçoivent pas vos clés.

Dans l'éditeur, cliquez sur *Lancer le test* au bout de sa ligne : il s'exécute dans le terminal. Avec la palette, *Test Radar : lancer le test à cette ligne* lance celui où est le curseur et montre son résultat dans Test Radar. Un test dont le nom est fabriqué pendant l'exécution n'a pas ce bouton.

## Les lignes essayées

*Mesurer les lignes essayées* lance tous les tests et note chaque ligne par laquelle ils passent. La marge de l'éditeur montre ensuite un trait rouge devant une ligne jamais essayée, et un fin trait vert devant les autres ; *Lignes jamais essayées* liste les fichiers. *Comprendre ce changement* dit celles que vous venez d'ajouter sans qu'un test y passe. Une ligne essayée n'est pas une ligne vérifiée. Le réglage *Lignes essayées par les tests* retire ces traits.

La mesure marche avec Cargo, Go, pytest, `unittest`, Jest, Vitest, Mocha, Node, Bun, Maven, Gradle, .NET, PHPUnit, Ruby, Swift et Dart. S'il manque un outil, VYRON le dit et propose la commande qui l'installe. En C et C++, elle marche sous Linux avec CMake et GCC : VYRON construit à part, dans `build/covered`, sans toucher à votre construction. Rythme, Facile, bats, Elixir et Zig ne savent pas le dire.

## Les tests qui ouvrent une page

Quand un test de Playwright échoue, Test Radar montre ce qu'il y avait à l'écran : un clic ouvre l'image. Demandez ces images dans `playwright.config` avec `use: { screenshot: 'only-on-failure' }`. VYRON en garde une copie sur votre ordinateur, sans jamais l'envoyer à un modèle ; *Oublier l'historique* les efface.

## Les scripts Shell

Les scripts Shell se testent avec bats, quand le projet a des fichiers `.bats`. Pour vérifier un script, l'agent le lit avec `bash -n`, et avec ShellCheck s'il est installé : il ne lance jamais le script lui-même pour cela. Windows n'a pas de shell de ce genre : Git pour Windows en apporte un, et VYRON s'en sert.
