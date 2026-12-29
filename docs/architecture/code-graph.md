# Qui utilise quoi : les fonctions et les tests dans le graphe

*P2-04 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-understand/src/code.rs`. Il se voit dans Project Graph, et l'agent le consulte avec son outil `uses`.*

## Ce que VYRON sait dire
Pour une fonction, un type ou une constante : ce qui l'utilise, les tests qui l'essaient, même à travers d'autres fonctions, et ce qu'elle utilise. Tout est lu dans le projet, sans serveur de langage, sans rien lancer et sans IA. VYRON lui-même, 790 fichiers et 19 500 définitions, est lu en 0,9 s.

## « Qu'est-ce qui peut casser ? »
Le curseur dans une fonction, `Alt+Maj+F12` ouvre sa fiche avant toute modification (P2-05, `code/breaks.rs`) : les tests qui passent par elle, le code qui dépend d'elle de près ou de loin, ce qui reste à vérifier, et les tests qui échouaient déjà ou passent au hasard selon Test Radar. Si aucun test ne passe par elle, c'est dit en rouge.

La réponse est vérifiée en cassant pour de bon : un petit projet est compilé, chacune de ses fonctions est cassée à son tour, et les tests qui échouent sont exactement ceux annoncés (`crates/vyron-understand/tests/what_breaks.rs`). C'est la règle quand tous les liens sont sûrs. Une fonction peut aussi être appelée sans qu'un test vérifie ce qu'elle rend : VYRON voit l'appel, pas la qualité du test.

## La fiche d'un élément
Choisir un fichier ou une fonction ouvre sa fiche (P2-06, `project_graph/element.rs`) : ses premières lignes, les commits qui l'ont changé, les tests qui l'essaient, ce qui l'utilise et ce qu'il utilise.

- **L'histoire d'une fonction** est celle de ses lignes (`git log -L`) : un commit qui n'a changé que le reste du fichier n'y est pas. Des lignes pas encore dans un commit n'empêchent pas de retrouver les autres.
- **Vingt commits au plus** sont lus, et 400 lignes de code gardées. Rien n'est téléchargé : pour un projet en ligne ou cloné en partie, la fiche dit que l'histoire peut être incomplète.
- **Sans votre accord**, Git n'est pas lancé dans un projet : la fiche le dit, et montre le reste.
- **Le délai** : le code et l'histoire sont lus à part, sans arrêter la fenêtre. Le script des mesures ouvre quarante fiches d'un projet de 500 modules ; l'objectif est de 100 ms ([les objectifs de vitesse](../quality/performance-targets.md)).

## Les failles, les agents et vos questions
Depuis P2-19 (`project_graph/around.rs` et `ask.rs`), le graphe montre aussi ce qui se passe autour du code.

- **Les failles** sont celles de Security Scanner, relues à l'ouverture. Un bouclier marque le fichier ou le dossier, de la couleur de la plus grave ; les tests ne le colorent pas. Une fonction ne montre que celles de ses lignes.
- **Les agents** sont ceux du projet qui travaillent ou dont les changements vous attendent. Une fusée marque les fichiers qu'ils changent et le dernier où ils sont allés. Un clic ouvre leur conversation.
- **Une question** part avec ce que vous regardez : ses liens, ses tests, ses failles, ses agents, et 200 lignes de son code au plus. Chaque élément porte un numéro, vingt au plus de chaque sorte.
- **Les éléments cités** sont listés sous la réponse et mènent à leur place. Un numéro que VYRON n'a jamais donné est signalé, comme une réponse qui ne cite rien. Citer un élément ne prouve pas que la phrase est juste.

Le passage des secrets est celui de toutes les demandes : un fichier privé ne part pas sans votre accord.

## La vitesse, les enchaînements et les fichiers produits
Depuis P3-21 (`project_graph/making.rs`), le graphe dit aussi ce qu'un élément coûte et ce qui le fabrique. Rien n'est lancé : VYRON lit ce qui est déjà là.

- **Les points lents** sont les fonctions mesurées dans l'onglet « Par fonction » de Performance Observatory depuis l'ouverture de VYRON. Une flamme marque le fichier d'une fonction qui prend au moins 5 % du temps ou de la mémoire. Un clic mène à sa ligne.
- **Les enchaînements et la CI** : pour un fichier ou un dossier, les étapes de `vyron.workflow.toml` et les jobs de la CI qui le construisent, l'essaient ou le vérifient, avec leur dernière fin ici. Un clic ouvre l'étape, ou le job dans Visual Pipeline.
- **Les fichiers produits** : ceux que VYRON a gardés de cette étape, et ceux qu'un job de la CI donne. Un clic sur un fichier gardé ouvre sa version : de quel commit il vient, et avec quels outils.

Une étape est reliée aux fichiers par sa commande : `cargo test -p shop` essaie la crate `shop` et les fichiers du projet qu'elle utilise, `cargo build` les construit tous (`crates/vyron-understand/src/makers.rs`). Une étape qui fait un installateur à partir de ce que d'autres ont construit porte sur la même chose qu'elles.

Ce que fait un script n'est pas lu. S'il en sort des fichiers, l'étape est montrée pour le projet entier ; sinon elle ne l'est pas. Un nom de fichier que la CI calcule n'est montré que par sa partie lisible.

## Les parties du projet, et ce qui les rendrait plus simples
*P9-02, 29/12/2026. Le code : `architecture.rs`, `code/apart.rs` et `code/flows.rs`, et la page `project_graph/parts.rs`. Dans un terminal : `cargo run -p vyron-understand --example architecture -- <dossier>`.*

Une partie est un dossier ; en Rust, une crate, ou un module quand il n'y a qu'une crate. Les essais, les exemples et les mesures n'en sont pas : ils utilisent tout. Quatre nombres : les parties, les paires de parties liées, les cercles, et la part moyenne des fichiers qu'un changement peut toucher, de près ou de loin. Un dossier et un dossier qu'il contient ne font pas un cercle : le second est un détail du premier.

Deux propositions, calculées sans IA. Chacune fait baisser un nombre, et aucune n'ajoute de cercle :
- **déplacer** les fichiers qu'une seule autre partie utilise et qui n'ont plus rien à faire chez eux, quand ils sont tout ce que cette partie y prend. Pas en Rust, ni en Go, ni en C : là, un fichier seul ne dit pas pourquoi il est rangé ainsi ;
- **couper** le lien le plus mince de chaque cercle qui reste.

| Projet | Fichiers liés en parties | Cercles | Propositions | Temps |
| --- | --- | --- | --- | --- |
| VYRON | 61 parties, 171 liens | 0 | 0 | 0,31 s |
| Un éditeur en TypeScript, 16 577 fichiers | 1 817 parties, 25 656 liens | 47 | 282 liens, 39 déplacements | 2,5 s |
| npm | 7 parties, 11 liens | 0 | 1 déplacement | 0,01 s |

*Comparer avec…* copie la version choisie dans un dossier temporaire, avec Git seul et sans rien télécharger, la lit, puis efface la copie.

### Les fichiers qui font plusieurs choses à la fois

Dans un fichier, deux définitions vont ensemble quand l'une utilise l'autre, quand elles sont du même type, ou quand l'une est écrite dans l'autre. Un lien incertain suffit : ce qui est dit séparé ne partage rien de visible. Un fichier est montré quand il a au moins deux groupes de 100 lignes. Les essais n'y comptent pas.

### Par où passent les données

Un type (structure, classe, interface, énumération) est montré quand une autre partie que la sienne le donne ou l'utilise :
- **donné** : des fonctions le rendent, d'après ce que leur première ligne écrit. En Python sans annotation, on ne le sait pas ;
- **utilisé** : toutes les autres définitions qui le nomment, hors de sa partie. Seuls les liens sûrs comptent.

Les types que le plus de parties voient viennent d'abord. Le nom d'un type ou d'une partie filtre la liste.

| Projet | Fichiers à diviser | Types qui passent | Temps, une fois le code lu |
| --- | --- | --- | --- |
| VYRON | 15 | 1 011 | 0,15 s |
| Le même éditeur en TypeScript | 32 | 2 726 | 0,37 s |
| Un hébergeur en Rust | 2 | 341 | 0,04 s |

Ce qu'il ne dit pas : le chemin d'une valeur dans une fonction, ligne après ligne ; ce qui passe par un fichier, une base de données ou le réseau ; un type qu'une bibliothèque définit. Au-delà de 20 000 fichiers, le reste du projet n'est pas lu, et la fenêtre dit combien l'ont été.

## Ce qui change d'habitude ensemble

« Comprendre ce changement » nomme aussi les fichiers qui changent presque toujours avec ceux que vous modifiez, et qui manquent ici : la traduction d'une autre langue, le test d'à côté, un nombre écrit à deux endroits. C'est une prévision, tirée du seul historique de Git, sans IA (`crates/vyron-understand/src/habits.rs`).

- Les 100 derniers commits du projet comptent, sauf ceux de plus de 30 fichiers : ils changent tout d'un coup et ne disent aucune habitude.
- Un fichier est nommé quand la part des commits communs est d'au moins 80 %, en prenant le bas de ce que ces commits permettent de croire (Wilson, neuf fois sur dix). Il faut donc au moins 7 fois sur 7, ou 19 fois sur 20.
- Rien n'est nommé pour une fusion, pour un changement de plus de 30 fichiers, ni un fichier disparu ou hors du dossier ouvert.

**Mesuré sur l'historique de VYRON** (300 derniers commits), en cachant chaque fichier de chaque commit tour à tour, avec les seuls commits d'avant :

| Ce qui est demandé | Résultat |
| --- | --- |
| Commits tels qu'ils sont, où un fichier est nommé | 25 sur 205 |
| Fichiers cachés retrouvés | 415 sur 2 289 (18 %) |
| Noms donnés qui sont le fichier caché | 66 % |

Avec tout l'historique au lieu des 100 derniers commits, un nom sur cinq seulement serait juste : les vieilles habitudes trompent. Pour refaire la mesure sur un autre projet : `cargo run -p vyron-understand --example habits -- <dossier>`.

## Comment un lien est décidé
Chaque nom écrit dans une fonction est rapproché d'une définition, comme son langage le ferait :

- **Le fichier d'abord**, puis ce qu'il importe, puis son paquet ou son module.
- **Une méthode** suit le type de l'objet, quand il est écrit tout près : `cart: Cart`, `cart := shop.New()`, `new Cart()`.
- **Ce qui vient d'une bibliothèque** n'est pas pris pour une fonction du projet.
- **Un lien est sûr** quand une seule définition l'explique. **Sinon il est marqué « ? »** : c'est peut-être une autre du même nom. Au-delà de trois définitions possibles, VYRON n'en propose aucune.

Un test est « à deux étapes » quand il appelle une fonction qui appelle la vôtre. Les chemins faits de liens sûrs passent d'abord.

## Vérifié avec les serveurs de langage
Des définitions sont tirées au sort, toujours les mêmes. Pour chacune, le serveur de son langage dit où elle est utilisée, et ses réponses sont comparées aux liens de VYRON.

| Projet | Définitions | Liens sûrs qui sont justes | Liens trouvés |
|---|---|---|---|
| cobra (Go) | 397 | 99,8 % | 99,7 % |
| chi (Go) | 307 | 99,9 % | 86,2 % |
| pytest (Python) | 300 | 99,1 % | 91,9 % |
| walkdir (Rust) | 87 | 100 % | 98,6 % |
| indexmap (Rust) | 300 | 97,6 % | 94,6 % |
| zod (TypeScript) | 250 | 98,4 % | 94,4 % |

Les noms définis plus de trois fois dans un projet sont hors du tirage. Les liens marqués « ? » sont faux une fois sur deux ou plus, selon le projet : la marque dit vrai, il faut vérifier. Rythme et Shell n'ont pas de serveur pour comparer : leurs liens ont été relus à l'œil, sur le site et les scripts de VYRON.

Pour refaire la mesure : `cargo build --release -p vyron-understand --example links`, puis `python3 scripts/liens.py LIENS PROJET .go 400 gopls`.

## Ce qu'il ne voit pas
- L'appel d'une méthode par une interface ou un trait, quand son nom est courant (`close`, `get`…).
- Le corps d'une macro, et le code écrit par un outil au moment de compiler.
- Un appel fait par son nom en texte, comme `getattr` en Python.
- Au-delà de 20 000 fichiers, et dans un fichier de plus de 1 Mo.
- Les fichiers privés, et ceux qui ne sont qu'en ligne. Une modification pas encore enregistrée compte une fois enregistrée.

« Aucun test trouvé » veut donc dire que VYRON n'en voit pas, pas qu'il n'en existe aucun.
