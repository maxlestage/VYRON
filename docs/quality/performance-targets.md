# VYRON : les objectifs de vitesse

*Ce que vous ne devriez jamais attendre, comment c'est mesuré, et ce qui alerte quand VYRON ralentit (P1-10, 27/12/2026). Les objectifs sont ceux de [la vision](../architecture/vision-plateforme.md) ; les derniers chiffres sont sur [la page Performances du site](https://maxlestage.github.io/VYRON/performance).*

« 95 fois sur 100 » veut dire : sur cent essais, quatre-vingt-quinze ont pris moins que ce temps. Une moyenne cacherait les quelques fois où l'on attend.

| Ce que vous faites | Mesuré sur | Fois | Objectif, 95 fois sur 100 | Chez GitHub, le 27/12/2026 |
|---|---|---|---|---|
| Taper une lettre | un fichier de 10 000 lignes | 100 | 50 ms | 19,9 ms |
| Ouvrir la palette de commandes | un projet de 50 modules | 40 | 100 ms | 63,9 ms |
| Chercher un fichier par son nom | un projet de 5 000 modules | 40 | 250 ms | 79,7 ms |
| Zoomer dans Project Graph | un projet de 500 modules | 60 | 100 ms | 50,8 ms |
| Ouvrir la fiche d'une fonction dans Project Graph | un projet de 500 modules et 30 commits | 40 | 100 ms | 78,1 ms |
| Lancer VYRON sur un projet déjà ouvert une fois | un projet de 50 modules | 20 | 2 000 ms | 368 ms |
| Lancer VYRON et reprendre une session | 10 fichiers ouverts | 20 | 3 000 ms | 216 ms |

Avant la première mesure, la palette mettait 160 ms à s'afficher en entier : elle apparaissait en fondu. Elle s'affiche maintenant d'un coup.

## Comment c'est mesuré

`scripts/delais.py chemin/vers/vyron delais.json` ouvre le vrai programme sur un écran virtuel, appuie sur les touches comme un clavier, et regarde l'écran toutes les millisecondes. Rien n'est ajouté à VYRON.

- **Le début** est la touche enfoncée, le cran de la molette, ou le lancement du programme.
- **La fin**, pour une lettre ou un cran de molette, est la première image qui change. Pour une liste ou une fenêtre, c'est quand presque tout ce qui devait s'afficher est là.
- **Les projets d'essai** sont fabriqués par le script, toujours les mêmes : du Rust, dont chaque module fait 100 lignes et se sert de trois autres au plus.
- **Le premier lancement** ne compte pas : il lit le disque et prépare ce que VYRON garde du projet. Les suivants sont « un projet déjà indexé ».
- **Sans carte graphique** : le processeur dessine l'image, et ce temps compte. Un ordinateur ordinaire va plus vite.

## Ce qui alerte

À chaque version construite, la CI refait ces mesures et les compare à celles gardées dans `packaging/delais.json`. Un temps deux fois plus long, et de plus de 30 ms, est mesuré une seconde fois. S'il l'est encore, le travail « Measures » devient rouge.

Une machine de GitHub est partagée, et son modèle change : en dessous du double, l'écart peut venir d'elle. Cette alerte voit donc un fort ralentissement, pas une lente dérive. Elle n'empêche ni une fusion ni une version. Le site garde alors les chiffres d'avant, jusqu'à ce que quelqu'un ait regardé.

Quand un temps change pour une bonne raison, le nouveau s'écrit dans `packaging/delais.json`, dans le même commit. Il vient d'une machine de GitHub, celle qui compare : la même version de VYRON y met une fois et demie à deux fois et demie le temps d'un autre ordinateur.

## Les gros projets
*P9-08, 29/12/2026. Mesuré à la main sur une machine de 4 cœurs, avec la version que vous installez.*

| Ce que fait VYRON | Sur quoi | Avant | Après |
|---|---|---|---|
| Lire toutes les fonctions et leurs liens | un vrai éditeur, 16 772 fichiers et 272 423 fonctions | 39,3 s, 1,7 Go | 7,1 s, 1,3 Go |
| Lire celles de VYRON | 1 173 fichiers | 2,1 s | 0,7 s |
| Ce qui rendrait ses parties plus simples | le même éditeur, 1 817 parties | 20 s | 2 s |
| Ouvrir Project Graph | 20 000 modules | 4,1 s, pour 3 000 fichiers lus | 5,0 s, pour 20 000 |
| Y zoomer, 95 fois sur 100 | 20 000 modules, 54 334 liens entre dossiers | 845 ms, une fois tout lu | 105 ms |

Les liens trouvés sont les mêmes, un par un : le même texte sort avant et après, sur VYRON et sur l'éditeur.

Sur ces 20 000 modules, VYRON s'ouvre en 0,3 s, une lettre s'affiche en 11 ms, un fichier se trouve par son nom en 55 ms et un mot dans tout le projet en 0,1 s. Rien n'était à corriger là.

Ce qui change à l'écran quand un projet est très gros :
- Project Graph lit 20 000 fichiers au lieu de 3 000, et dit combien l'ont été quand il en reste ;
- au-delà de 4 000 liens, ils sont de simples traits, et ceux de l'élément choisi gardent leur flèche ;
- au-delà de 20 000 liens, seuls ceux de l'élément choisi sont dessinés, et la fenêtre le dit.

Pour refaire la première mesure : `cargo run --release -p vyron-understand --example links -- <dossier>`.

## Ce qui n'est pas mesuré

- **De vrais ordinateurs**, avec leur carte graphique et leur écran. Il faudrait les vôtres : le même script y marche, sous Linux.
- **Windows et macOS** : le script lit la mémoire d'un écran virtuel de Linux.
- **Les gros projets, à chaque version** : les mesures au-dessus prennent trop de temps pour la CI, et sont refaites à la main.
