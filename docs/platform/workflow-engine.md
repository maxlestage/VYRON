# VYRON — les enchaînements

*P3-01 à P3-07, P3-16 à P3-19, P8-06 et P8-07 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 28/12/2026. Le code : `crates/vyron-workflow` (le fichier, son exécution et l'historique) et `crates/vyron-tools/src/workflows.rs` (la fenêtre ; le dessin est dans `workflows/drawing.rs`, le formulaire dans `workflows/changing.rs`).*

## Ce que cela change
Mise en forme, analyse, recherche de secrets, tests, construction : chacun se lançait à part, et c'était à vous de penser à tous. Un geste les lance maintenant dans l'ordre, et s'arrête au premier qui échoue ; ce qui n'attend personne avance en même temps. Le projet le décrit dans un fichier, que toute l'équipe partage.

## Le fichier
`vyron.workflow.toml`, à la racine du projet :

```toml
format = 1

[[workflow]]
id = "verify"
name = "Tout vérifier"

[[workflow.step]]
id = "secrets"
name = "Aucun secret dans les fichiers"
check = "secrets"

[[workflow.step]]
id = "tests"
task = "cargo: test"

[[workflow.step]]
id = "build"
run = "cargo build --release"
limit = "30m"

[[workflow.step]]
id = "notes"
run = "cargo doc --no-deps"
needs = ["secrets"]
```

Ici, `tests` et `notes` n'attendent que `secrets` : elles avancent en même temps, et `build` suit `tests`.

| Mot | Ce qu'il dit |
|---|---|
| `format` | la version de l'écriture : 1. Un fichier d'un format plus récent est refusé, et le dit |
| `id` | le nom court, unique : lettres sans accent, chiffres, `-` et `_` |
| `name` | le nom montré ; l'`id` sans lui |
| `run` | une commande, lancée à la racine du projet |
| `task` | une tâche du projet, par le nom que montre *Lancer une tâche…* |
| `check` | un contrôle de VYRON : `secrets`, `security` (les secrets et les problèmes graves) ou `architecture` (les [règles que le projet donne à son architecture](../guides/fr/understand-a-project.md)). Rien n'est lancé, les fichiers de tests sont laissés de côté |
| `extension` | une commande d'une de vos extensions, `nora.todos/check` : elle regarde les fichiers de `files`, un par un, et chaque remarque fait échouer l'étape, sauf celles qu'elle donne comme simples informations (API 1.9), qui sont seulement dites. [Le guide](../guides/fr/extension-checks.md) |
| `needs` | les étapes à finir avant. Sans lui, l'étape juste au-dessus ; avec `[]`, aucune |
| `when` | `passed` : si rien n'a échoué, c'est la règle sans lui. `failed` : si une étape qu'elle attend, de près ou de loin, n'a pas réussi. `always` : dans tous les cas |
| `on` | les systèmes où elle se lance : `linux`, `macos`, `windows`. Ailleurs, elle est laissée de côté |
| `limit` | le temps le plus long d'un essai de sa commande : `30s`, `10m`, `2h` ; un jour au plus |
| `tries` | combien d'essais au plus, de 1 à 10 |
| `ask` | une question : l'étape ne part que si vous êtes d'accord |
| `keys` | les noms des clés que sa commande reçoit, chacune dans une variable de ce nom. Leur valeur n'a pas de place dans le fichier |
| `files` | tout ce que sa commande lit. Tant que rien n'y change, l'étape n'est pas refaite. Sans lui, elle l'est chaque fois |
| `makes` | ce que sa commande fabrique : si cela manque ou a changé, elle est refaite |
| `keep` | ce qui reste de ce que sa commande fabrique : chaque version est [gardée](artifacts.md), comparée et vérifiée, et dit d'où elle vient |
| `writes` | les dossiers du projet où sa commande écrit. Dit, même vide (`[]`), il met l'étape [à l'abri](#construire-à-labri) |
| `internet` | avec `writes` : `true` lui laisse Internet. Sans lui, elle ne l'a pas |
| `at_once` | dans l'enchaînement : combien d'étapes en même temps, de 1 à 16. Sans lui, quatre, ou moins sur un petit ordinateur |
| `start` | dans l'enchaînement : ce qui peut le démarrer tout seul, `save` (vous enregistrez un fichier du projet) ou `commit` (vous faites un commit). Sans lui, votre clic seulement |
| `target` | dans l'enchaînement : le nom de l'endroit où il met le projet. Il [part d'une question](#déployer-et-revenir-en-arrière), jamais tout seul |
| `address` | avec `target` : la page à ouvrir pour voir le résultat, en `https://` ou `http://` |
| `back` | avec `target` : l'`id` de l'enchaînement qui y remet une version d'avant |

Une étape porte `run`, `task`, `check` ou `extension`, un seul des quatre. Un fichier tient au plus cent enchaînements de cent étapes.

## Refusé avant de commencer
Le fichier est lu en entier d'abord. **Toutes** ses erreurs sont montrées, chacune avec sa ligne, et rien ne se lance : un mot inconnu (un `needs` mal écrit changerait l'ordre sans le dire), une étape sans travail ou avec deux, un nom donné deux fois, une tâche ou un contrôle qui n'existe pas, une valeur qui ne convient pas, un délai sur un contrôle, un fichier hors du projet, une étape qui attend un échec sans attendre d'étape, et des étapes qui s'attendent l'une l'autre, montrées dans l'ordre où elles tournent.

## Une exécution
- Une étape part dès que celles qu'elle attend sont finies ; celles qui n'attendent personne avancent ensemble.
- **Après un premier échec, rien de nouveau ne part**, sauf ce qui le demande (`when`). Ce qui tournait déjà va à son terme : ce qu'il dit vaut la peine d'être lu. Le reste est dit « pas lancé ».
- **Arrêter arrête tout** : chaque commande en cours s'arrête avec ce qu'elle a lancé, et plus rien ne part, même `when = "always"`.
- Une commande qui dépasse son délai s'arrête de même, et le dit.
- Un nouvel essai attend une seconde, puis deux, quatre… trente-deux au plus. Il ne sert qu'à une commande en échec ou trop longue ; ce que vous arrêtez n'est jamais relancé.
- Une étape laissée de côté (un autre système, aucun échec) n'empêche pas les suivantes.
- Une commande passe par [le lancement unique](../architecture/runs.md) : elle finit toujours, et on sait comment. Une fin inconnue n'est jamais une réussite.
- Un contrôle qui n'a pas pu lire tous les fichiers ne dit pas « réussi ».
- **Ce qui se lance est ce que vous avez vu.** Si le fichier a changé depuis, la fenêtre montre le nouveau et attend un second clic.
- **La confiance** : rien ne part d'un dossier que vous n'avez pas approuvé.
- Un enchaînement continue pendant un court passage dans un autre projet, comme Build Flow : trente minutes au plus. Une commande de l'agent attend qu'il ait fini.

## Déployer, et revenir en arrière
*P8-06 et P8-07, 29/12/2026. [Le guide](../guides/fr/deploy.md). Le code : `crates/vyron-workflow/src/delivery.rs` et `crates/vyron-tools/src/workflows/delivering.rs`.*

- **Une question d'abord.** *Déployer…* montre la version qui part (l'étiquette du commit, et le commit), ce qui est en place, les commits de plus et ceux qui disparaîtraient, les fichiers modifiés hors de tout commit, et les étapes. Ces derniers sont signalés, pas refusés.
- **Ce que vous avez vu, ou rien.** Juste avant la première étape, VYRON relit le commit, l'étiquette et les fichiers modifiés. Si l'un a changé, rien ne part et la question revient.
- **Tout, chaque fois.** Aucune étape n'est sautée parce que rien n'a changé : la réponse d'avant valait pour ce qui est déjà là-bas. Un déploiement coupé ne se reprend pas ; il repart de la question.
- **Noté avant de partir.** S'il ne peut pas être noté, il ne part pas. Une seule fenêtre à la fois déploie vers une cible.
- **« En place »** est le dernier qui a réussi. Si un autre a échoué ou s'est arrêté depuis, la fenêtre dit que ce n'est plus certain.
- **Revenir en arrière** lance l'enchaînement de `back` avec les variables de la version choisie. Il ne se lance pas autrement : il lui faut une version où revenir. C'est à lui de retrouver ses fichiers ; VYRON ne touche ni au dossier ni aux branches.
- Les modèles de *Ajouter un déploiement…* (P8-08) sont dans `crates/vyron-workflow/src/ready.rs` : un nom, les fichiers que le service lit, sa commande. En ajouter un, c'est ajouter une ligne à cette liste.
- Les commandes reçoivent `VYRON_TARGET`, `VYRON_COMMIT` et `VYRON_VERSION`, vides quand VYRON ne sait pas.
- **Les limites** : VYRON ne connaît que ce qui est parti de cet ordinateur, et ne regarde pas la cible. Un fichier changé pendant les étapes peut partir aussi. Essayé avec des cibles sur cet ordinateur seulement, jamais sur un vrai serveur.

## Le dessin
- Chaque étape est une carte, à droite de celles qu'elle attend ; une flèche va de l'une à l'autre. Celles qui partent ensemble sont l'une sous l'autre.
- **Tout se lit en mots**, jamais à la couleur seule : en cours et depuis quand, passée, en échec et avec quel code, attend votre accord, pas lancée, laissée de côté et pourquoi. Un lecteur d'écran lit la même chose.
- Une flèche en pointillés mène à une étape qui ne part pas seulement quand tout s'est bien passé (`when`).
- Une attente déjà dite par une autre n'a pas de flèche : si C attend B et que B attend A, « C attend A » n'ajoute rien.
- Cliquez sur une carte : dessous, sa commande en entier, ses réglages, sa fin et ce qu'elle écrit, ou la question qu'elle vous pose. Sans choix de votre part, VYRON montre l'étape qui tourne, qui attend ou qui a échoué.
- *Voir en liste* remet les étapes l'une sous l'autre ; *Voir le dessin* revient. Le choix vaut jusqu'à la fermeture de VYRON.

## Changer sans écrire le fichier
- Sous le dessin, *Changer* ouvre les réglages de l'étape choisie et *Ajouter une étape après* en prépare une nouvelle. Le dessin du haut montre tout de suite ce que l'enchaînement devient ; rien n'est écrit avant *Enregistrer*.
- Pour relier deux étapes, cochez celle qu'il faut attendre, ou cliquez sur elle dans le dessin. Celles qui attendent déjà la vôtre ne peuvent pas être choisies : elles s'attendraient l'une l'autre.
- **Seuls les mots que vous changez sont écrits.** Le reste du fichier ne bouge pas d'un caractère : commentaires, lignes vides, ordre des mots, fins de ligne. Le commentaire d'un réglage retiré reste, sur sa propre ligne.
- Une étape sans `needs` attend celle du dessus. Quand un ajout ou un retrait lui en donnerait une autre, VYRON écrit son `needs` : aucune étape ne se met à en attendre une autre sans que vous l'ayez demandé.
- *Retirer cette étape* emporte aussi le commentaire juste au-dessus d'elle. Celles qui l'attendaient attendent ce qu'elle attendait.
- Un réglage impossible est dit en mots et *Enregistrer* reste gris. Si le fichier a changé entre-temps, ou s'il a des changements non enregistrés dans l'éditeur, rien n'est écrit.
- *Ajouter un enchaînement* demande son nom et sa première étape ; *Changer l'enchaînement*, son nom, ce qui peut le démarrer tout seul et combien de ses étapes avancent ensemble. Il peut aussi le retirer, après confirmation, avec le commentaire juste au-dessus. Le dernier du fichier reste, et celui vers lequel un déploiement revient aussi.
- Dire qu'un enchaînement peut démarrer tout seul ne suffit pas : votre accord, dans la fenêtre, reste demandé.
- *Annuler la modification* remet le fichier d'avant, un changement après l'autre, tant que personne d'autre ne l'a touché.

## Reprendre, et retrouver
- Chaque étape partie ou finie est notée aussitôt [sur le disque](../architecture/storage-architecture.md), avant que la suivante parte.
- **VYRON fermé ou tué au milieu** : à l'ouverture suivante, la fenêtre dit à quelle étape et propose *Reprendre*. Ce qui était fini n'est pas refait ; une étape coupée repart de son début. Il en va de même de ce que vous avez arrêté vous-même.
- **Reprendre n'est offert que pour les mêmes étapes** : si elles ont changé dans le fichier, il faut relancer. Si un autre fichier du projet a changé depuis, VYRON le nomme, car ce qui était « réussi » ne l'est peut-être plus. C'est à vous de choisir.
- *Historique* garde les cinquante dernières exécutions du projet, avec les dernières lignes de chaque étape.
- **Une limite** : une commande en cours quand VYRON est tué n'est pas toujours arrêtée avec lui. Le plus souvent, elle finit en écrivant dans une sortie fermée ; une commande muette peut tourner encore quand vous reprenez.

## Ce que ses exécutions apprennent
Les cinquante exécutions gardées servent aussi à cela. Aucun modèle, aucun envoi : un calcul, sur cet ordinateur, d'après les vingt dernières.

- **La durée habituelle** s'affiche quand chaque étape a fini trois fois : le temps du milieu des cinq dernières, en comptant celles qui avancent ensemble. Pendant l'exécution, c'est le temps qui reste.
- **Une étape bien plus longue que d'habitude** le dit : plus de deux fois la plus longue des dix dernières, et dix secondes de plus.
- **Les conseils** ne parlent que de ce qui s'est vu au moins trois fois :

| Ce qui s'est vu | Ce que propose le conseil |
|---|---|
| Une étape attend celle du dessus sans le dire dans `needs`, et les lancer ensemble ferait gagner dix secondes et un cinquième du temps | ne plus l'attendre |
| Une étape de dix secondes ou plus est refaite à chaque fois | dire ce qu'elle lit, dans `files` |
| Elle échoue, puis passe sans que ses fichiers aient changé, ou au deuxième essai | la regarder : elle n'est pas fiable |
| Ses nouveaux essais n'ont jamais aidé | un seul essai |
| Sa limite de temps l'arrête, ou une étape sans limite a été arrêtée à la main | une limite à sa mesure |
| C'est toujours elle qui arrête l'enchaînement | la regarder |

- **Rien ne change sans vous** : un conseil ouvre les réglages de l'étape, déjà remplis ; seul *Enregistrer* écrit, et *Annuler la modification* revient en arrière.
- **Mesuré** sur trente exécutions vertes de la CI de VYRON (396 durées d'étapes de vingt secondes ou plus) : la moitié des durées annoncées tombent à moins de 18 % de la vraie, six sur dix à moins de 25 %. Prévenir à deux fois la durée habituelle se trompait 16 % du temps ; à deux fois la plus longue, 2,5 %.

**Les limites** : VYRON ne voit pas pourquoi une étape en attendait une autre ; à vous de dire si elle en a besoin. Une exécution dans un conteneur et une autre ici comptent ensemble. Changer la commande d'une étape repart de zéro pour elle. Seules comptent les exécutions de cet ordinateur.

## Ne pas refaire ce qui n'a pas changé
```toml
[[workflow.step]]
id = "tests"
run = "python3 -m unittest discover"
files = ["src", "tests", "*.toml", "!src/essais"]

[[workflow.step]]
id = "site"
run = "npm run build"
files = ["site", "package-lock.json", "!site/node_modules"]
makes = ["dist"]
```

- **L'étape dit ce qu'elle lit.** Quand son tour vient, VYRON compare le contenu de ces fichiers à celui de la dernière fois qu'elle a réussi. Rien n'a changé : elle est dite « inchangée », avec la date de ce passage, et sa commande ne part pas. *Tout refaire* la relance quand même.
- **Les noms partent de la racine du projet.** Un dossier vaut pour tout ce qu'il contient ; `*` et `?` remplacent des lettres, `**` des dossiers, et `!` devant un nom le laisse de côté. `.git` et `__pycache__` ne comptent jamais.
- **Tout compte, sauf ce qui est écarté** : un fichier de plus, de moins, renommé, devenu exécutable, ou que Git ignore. La date d'un fichier ne compte pas, son contenu oui.
- **Au moindre doute, elle est refaite**, et la fenêtre dit pourquoi : un nom qui ne mène à rien, un fichier illisible, un lien, des fichiers qui changent pendant qu'elle tourne, plus de 100 000 fichiers ou de 4 Go.
- Elle est refaite aussi si sa commande, ses mots `files`, `makes` et `keep` ou le chemin des programmes (`PATH`) ont changé, si la dernière fois a échoué, si l'historique est effacé, et au bout de sept jours.
- **Une extension** suit la même règle : elle n'est pas refaite quand ni ces fichiers, ni elle, ni ses permissions n'ont changé. Celle qui lit le projet elle-même, ou qui garde des données, l'est chaque fois.
- **Refusé** avec `ask`, `keys`, `check` et `when` : publier, prévenir ou contrôler se fait chaque fois.
- **Les limites** : VYRON croit ce que dit `files`. Une étape qui lit autre chose (un fichier oublié, le résultat d'une étape d'avant, un serveur, une variable, un outil mis à jour) ne sera pas refaite pour cela avant sept jours. Nommez aussi ce que les étapes d'avant fabriquent pour elle.

## Construire à l'abri
Une construction lance du code que personne n'a lu : celui de chaque dépendance. Il voit d'ordinaire tout ce que vous voyez. Une étape qui dit où elle écrit travaille derrière [le mur](../security/sandboxing.md) des commandes de l'agent :

```toml
[[workflow.step]]
id = "fetch"
run = "cargo fetch --locked"

[[workflow.step]]
id = "build"
run = "cargo build --release --locked"
writes = ["target"]
```

| | Ce que fait une étape à l'abri |
|---|---|
| Lire | le projet, sauf ses fichiers privés (`.env`, une clé, un mot de passe dans les réglages de Git), le système, vos outils, et les réglages de Cargo des dossiers au-dessus s'ils ne contiennent pas de clé |
| Écrire | les dossiers de `writes`, et deux dossiers vides à elle, effacés à la fin |
| Vos fichiers, vos clés, vos autres projets | rien |
| Vos variables | le chemin des programmes, la langue, les réglages d'un compilateur ; aucune autre |
| Internet | non, sauf `internet = true` |

- Un dossier de `writes` qui n'existe pas est créé. Ce ne peut être ni le projet entier, ni un lien, ni `.git` ou `.vyron` : une commande qui y écrirait serait lancée plus tard, sans mur.
- Une étape qui a besoin d'un fichier privé le nomme en entier dans `files`. Avec `keys`, elle reçoit sa clé comme les autres.
- Téléchargez dans une étape, construisez dans la suivante : la construction n'a alors pas besoin d'Internet.
- **Sans mur, l'étape n'est pas lancée**, et l'enchaînement échoue en le disant : c'est le cas sous Windows, et avec un Linux d'avant 6.2. Un projet peut y prévoir une autre étape, avec `on = ["windows"]`.

**Les limites** : le mur protège votre ordinateur, pas le résultat. Un programme construit à l'abri par une dépendance piégée peut l'être aussi ; le lancer vous-même le met hors du mur, comme une étape sans `writes` qui reprend le même dossier. Avec `internet = true`, ce que contient le projet peut partir. Dans un second dossier de travail de Git (*worktree*), une construction qui interroge Git n'a pas de réponse.

## Donner une clé à une étape
```toml
[[workflow.step]]
id = "publish"
run = "scripts/publier.sh"
keys = ["SHOP_TOKEN"]
ask = "Publier la boutique ?"
```

- **Le fichier nomme la clé, vous la donnez.** Au premier lancement, la fenêtre montre chaque clé demandée et les commandes qui la recevront. *Donner et lancer* la garde dans le trousseau de votre système, sous le nom de ce projet : un autre projet qui demande le même nom ne l'a pas.
- **Votre accord vaut pour ces commandes-là.** Une étape nouvelle, ou une commande changée, par vous, un collègue ou un agent, est montrée à nouveau avant de recevoir quoi que ce soit. Ce que VYRON retient de votre accord est dans le trousseau aussi, pas dans un fichier qu'on pourrait modifier.
- **Elle n'est écrite nulle part.** Elle passe par une variable, jamais par la ligne de commande, et seule l'étape qui la demande la reçoit. Dans ce que les étapes écrivent, elle est remplacée par `••••` avant d'être montrée ou gardée : telle quelle, dans une adresse, dans du JSON ou en base64, même coupée entre deux morceaux d'une longue ligne.
- **Sans trousseau, ou s'il est verrouillé**, la clé collée sert à ce lancement seulement, et la fenêtre le dit. Aucun fichier ne la reçoit.
- *Clés* montre celles de l'enchaînement sans rien lancer ; *L'oublier* retire la clé et votre accord.
- **Les limites** : la commande, elle, voit la clé. VYRON regarde la commande écrite dans le fichier, pas ce que fait le script qu'elle appelle : `scripts/publier.sh` peut changer sans que la question revienne. Une clé qu'une commande transforme (chiffrée, retournée, écrite lettre par lettre) n'est pas reconnue. Une clé tient sur une ligne.

## Une étape qui demande votre accord
- Quand son tour vient, elle attend, sans limite de temps. La fenêtre montre la question, la commande et deux boutons ; les étapes qui n'en dépendent pas avancent.
- **Seul votre clic y répond.** Aucune commande, aucun raccourci, aucune extension et aucun agent n'a ce pouvoir ; un test lit le code pour s'en assurer.
- Refusée, elle arrête ce qui la suit, comme un échec. *Reprendre* permet de changer d'avis.
- VYRON fermé pendant ou après la question, avant la fin de l'étape : la reprise la pose à nouveau.
- Si une autre étape échoue entre-temps, la question disparaît.
- **Un agent ne change pas ce fichier en silence** : `vyron.workflow.toml` compte parmi les fichiers qui lancent du code. L'agent de VYRON demande avant de l'écrire, et la relecture de tout agent le signale.
- Sans fenêtre (l'exemple plus bas), personne n'est là pour répondre : l'étape est refusée, et une étape à clé ne part pas.

## Démarrer tout seul
Avec `start = ["save", "commit"]`, la fenêtre montre une case, *Démarrer tout seul*. **Le fichier propose, la case décide** : tant que vous ne l'avez pas cochée sur cet ordinateur, rien ne part. Un collègue qui reçoit le projet la coche, ou non, chez lui.

- **Ce qui le démarre, c'est vous** : l'enregistrement que vous demandez et le commit que vous faites, dans VYRON. L'enregistrement automatique, un agent, un outil, un `git commit` au terminal n'y font rien.
- **Il ne peut pas se relancer sans fin** : ce qu'un enchaînement écrit ou valide avec Git n'est pas un geste de vous. Ce que vous enregistrez pendant qu'il tourne demande un seul passage de plus, à la fin. L'arrêter annule ce qui attendait.
- **Votre accord vaut pour ces étapes-là.** VYRON garde l'enchaînement tel que vous l'avez vu ; un mot changé, et il ne part plus : c'est dit une fois, et la fenêtre attend que vous cochiez de nouveau.
- **Un dossier non approuvé ne déclenche rien** : son fichier n'est même pas lu. Une confiance retirée arrête tout, case cochée ou non.
- Une étape à clé part si vous avez déjà donné la clé à cette commande ; sinon VYRON dit d'ouvrir la fenêtre, une fois. Une étape `ask` attend votre clic, comme d'habitude.
- Fenêtre ouverte, rien ne démarre tout seul : ce que vous regardez ne change pas sous vos yeux.

VYRON l'apprend par l'événement [`PersonDid`](../architecture/event-system.md#un-geste-de-la-personne), et votre choix est dans [`alone.json`](../architecture/storage-architecture.md#les-enchaînements-lancés).

## VYRON se construit ainsi
Le dépôt a son propre `vyron.workflow.toml` : mise en forme, dépendances, analyse, secrets, tests, tests des scripts, programme. L'analyse et le programme se font à l'abri. Un second enchaînement, `installers`, fait ses installateurs pour Linux ou macOS et les garde. Sans la fenêtre :

```sh
cargo run -p vyron-workflow --example run -- .
```

Le programme fabriqué est alors gardé dans le dossier temporaire du système, sous `vyron-kept`.

## Ce qui n'y est pas encore
- Un fichier dont les étapes ne sont pas sous `[[workflow.step]]` ne se change qu'à la main.
- Un mur sous Windows. Une étape sans `writes` n'en a nulle part : elle reçoit les variables de VYRON, et ses clés en plus.
- Partir à l'enregistrement d'un fichier précis, ou à l'ouverture du projet. Dans un projet en ligne, publier ne compte pas comme un commit.
