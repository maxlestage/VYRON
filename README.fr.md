# VYRON — Code without limits.

[English](README.md) · **Français** · [Español](README.es.md)

**VYRON**, l'IDE professionnel de nouvelle génération écrit exclusivement en Rust (`crates/`), et son site de présentation (`site/`).
Le site est écrit **uniquement en [Rythme](https://github.com/maxlestage/Rythme)**, avec le framework web **[Facile](https://github.com/maxlestage/Facile)**.

**En ligne :** https://maxlestage.github.io/VYRON/

## Ce qu'il contient

- **16 pages par langue** : l'accueil, 13 pages (fonctionnalités, langages, outils, IA, extensions, exclusivités, architecture, performances, sécurité, téléchargement, feuille de route, FAQ, à propos), les mentions légales et la confidentialité. Chaque page a sa couleur, un en-tête animé, et des liens vers les pages précédente et suivante.
- **3 langues** : français (`/`), anglais (`/en/`) et espagnol (`/es/`), avec `hreflang`, un sitemap et une page 404 traduite.
- **Mobile first**, sans aucun défilement horizontal, quelle que soit la largeur (vérifié de 320 px au bureau).
- **Beaucoup d'animations**, en CSS seul : transitions entre les pages (View Transitions), où l'icône d'une carte s'envole vers l'en-tête de sa page ; aurore, étoiles, lettres en 3D, frappe, compteurs, apparitions au défilement, jauges, orbites et bandeau défilant. Toutes s'arrêtent avec `prefers-reduced-motion`.
- **4 îlots vivants écrits en Rythme**, compilés en WebAssembly par Facile :
  - un éditeur qui tape du Rust, du RYTHME et du Python, avec suggestions IA et compilation ;
  - une palette de commandes ;
  - un assistant IA qui propose un diff ;
  - un sélecteur de thèmes.
- **PWA** : un manifeste, un service worker, un mode hors ligne et des icônes installables.
- **Un footer complet** : produit, fonctionnalités, développeurs, écosystème, plateformes, pages légales et choix de la langue.

## Le logiciel (7 phases sur 10 terminées)

VYRON lui-même est dans `crates/`, en Rust (édition 2024, Rust 1.100), avec une interface dessinée par **egui**.

```
crates/
  vyron-core        commandes, raccourcis, langages, journal, textes fr / en / es
  vyron-editor      le moteur de texte de VYRON : une corde équilibrée, sélections, historique
  vyron-settings    réglages TOML (utilisateur, puis projet), thèmes, dossiers récents
  vyron-filesystem  arborescence, UTF-8 / UTF-16, LF / CRLF, enregistrements atomiques, fil des fichiers
  vyron-git         Git : état du dépôt, lignes modifiées, valider, branches, synchroniser
  vyron-lsp         les serveurs de langage (LSP) : erreurs, complétion, définitions, renommage
  vyron-terminal    le terminal : le shell dans un pseudo-terminal, un émulateur VT complet
  vyron-dap         le débogueur (DAP) : lldb-dap, GDB, debugpy, Delve
  vyron-ai          l'assistant : fournisseurs, modèles locaux, tokens et prix
  vyron-agent       l'agent autonome : des outils confinés au projet, chaque changement annulable
  vyron-extensions  les extensions : bac à sable Wasmtime, permissions, installation, catalogue
  vyron-extension-sdk  le SDK Rust officiel pour écrire une extension
  vyron-nvim        Neovim (facultatif) : nvim --embed, fenêtre par fenêtre (ext_multigrid), comme Neovide
  vyron-ui          la fenêtre : menus, explorateur, onglets, éditeur, panneaux, palette, préférences
  vyron-app         le programme `vyron`
themes/             35 thèmes : 31 de VYRON, Ayu (Dark, Mirage, Light) et Dracula
```

Ce qui fonctionne aujourd'hui : ouvrir un dossier ou des fichiers (aussi par glisser-déposer), parcourir le projet et travailler sur ses fichiers depuis l'explorateur (clic droit : nouveau fichier ou dossier, `a/b/c.rs` créant les dossiers en chemin, renommer, mettre à la corbeille, copier le chemin, montrer dans le gestionnaire de fichiers, un terminal dans ce dossier), réordonner les onglets en les faisant glisser, fermer les onglets par poignées (clic droit sur un onglet : les autres, ceux de droite, ceux enregistrés, tous ; VYRON demande pour chaque fichier modifié, l'un après l'autre ; `Ctrl+Maj+T` rouvre le dernier fermé, le curseur à sa place), éditer avec annuler et rétablir, enregistrer sans jamais laisser de fichier à moitié écrit (ou laisser VYRON enregistrer tout seul, un moment après la dernière modification ou en quittant l'onglet : *Fichier › Enregistrement automatique*), suivre les fichiers modifiés par un autre programme (Git, un formateur…) : relus s'il n'y a rien de non enregistré, sinon un avertissement et *Recharger depuis le disque*, garder l'encodage et les fins de ligne de chaque fichier, la palette de commandes (`Ctrl+Maj+P`), aller au fichier, rechercher et remplacer, rechercher dans tout le projet, les préférences, 35 thèmes, trois langues, des panneaux qu'on redimensionne et qu'on masque, une confirmation avant de perdre des modifications, et le lancement suivant reprend là où vous en étiez : le dernier dossier, ses onglets, chaque curseur à sa place (chaque dossier récent garde ses propres onglets ; *Reprendre là où vous en étiez*, dans les préférences, le désactive). Les emplacements des phases suivantes sont déjà dans la fenêtre, chacun indiquant la phase qui l'apporte.

### Une interface faite pour les longues journées

VYRON est son propre éditeur : il n'a besoin d'aucun autre logiciel et n'en importe rien. Son interface est pensée pour ceux qui passent leurs journées devant un écran.

- **Des îlots** : l'explorateur, l'éditeur et les panneaux flottent sur un fond plus sombre, aux coins arrondis et aux bordures douces ; les barres de titre et d'état s'y fondent, pour que seul le code ressorte.
- **35 thèmes**, chacun avec ses 36 couleurs de code, à choisir dès l'écran d'accueil (filtre Tous, Sombres, Clairs) :
  - les thèmes de VYRON : Dark, Light (sur un papier chaud), **Ember** (chaud, avec peu de lumière bleue, pour le soir), Aurora, **Abyss** (les grands fonds, bleu et calme), **Nebula** (violet et rose), **Sylve** (une forêt la nuit), **Dune** (sable et terre cuite, clair), **Sakura** (rose pâle, clair), **Nuit** (bleu d'encre et lune d'argent), **Aube** (ciel de pêche, clair), **Néon** (enseignes rose, cyan et vert sur fond noir), **Papier** (encre noire sur papier, très peu de couleurs, clair), **Forêt** (pins et feuilles d'automne), **Océan** (sarcelle et corail), **Carbone** et **Graphite** (gris neutres, accent sarcelle ou ambre), **Ardoise** (bleu gris et lavande), **Crépuscule** (prune et soleil couchant), **Givre** (bleu pâle, clair), **Contraste** (le plus fort contraste, pour les yeux qui en ont besoin), **Volcan** (basalte et lave), **Cacao** (chocolat et caramel), **Bordeaux** (lie-de-vin et vieil or), **Phosphore** (le vert d'un vieux terminal), **Encre** (presque sans couleurs, pour lire la nuit), **Prisme** (des couleurs que distinguent aussi les yeux daltoniens, d'après la palette d'Okabe et Ito), **Lavande**, **Menthe**, **Corail** et **Brume** (clairs) ;
  - **Ayu** Dark, Mirage et Light, d'Ike Ku, et **Dracula**, de Zeno Rocha, repris avec leurs couleurs d'origine sous licence MIT (la notice est dans chaque fichier de `themes/`).
  Un test vérifie que le texte et chaque couleur de code restent lisibles sur le fond de chaque thème.
- **Mode concentration** (`Ctrl+Alt+Z`) : il ne reste que le code, dans une colonne centrée.
- **Éditeur divisé** (`Ctrl+\`, *Affichage › Diviser l'éditeur*) : deux côtés, chacun avec son défilement, ses curseurs et ses blocs repliés, même sur le même fichier ; ce qui est tapé d'un côté s'affiche aussitôt de l'autre, dont les curseurs suivent le texte. Un clic choisit un côté, tout comme `Ctrl+1` et `Ctrl+2` ; les onglets, l'explorateur et les commandes agissent sur le côté choisi. `Ctrl+\` à nouveau les réunit.
- **Assistant** (`Ctrl+L`, l'onglet ✦ du panneau de droite) : une conversation avec le modèle de votre choix. Il marche tout de suite, gratuit et sans clé (Pollinations) ; Ollama et LM Studio gardent tout sur votre machine ; une vingtaine d'autres fournisseurs sont prêts (OpenRouter, Groq, Gemini, Mistral, Cerebras, GitHub Models, Hugging Face, Anthropic, OpenAI, DeepSeek…), plus tout serveur compatible OpenAI. Les modèles sont lus en direct chez le fournisseur, les gratuits marqués ; la clé se colle dans les réglages (*Enregistrer et tester* vérifie qu'elle marche) et reste dans `keys.toml`, un fichier que vous seul pouvez lire, jamais dans les réglages ; à défaut, elle est lue dans la variable d'environnement du fournisseur (`GROQ_API_KEY`…), et un projet ne peut pas rediriger l'assistant. Le **niveau de réflexion** (Faible, Moyenne, Élevée, Extra, Max) est traduit pour chaque fournisseur, avec un nouvel essai sans lui s'il le refuse ; le **raisonnement** des modèles qui réfléchissent se déplie au-dessus de la réponse. La sélection, ou le fichier actif et la ligne du curseur, accompagne la question (un clic sur sa pastille la retire) ; la réponse s'écrit au fil de l'eau, en Markdown, et chaque bloc de code va au curseur ou dans le presse-papiers d'un clic. Rien n'est envoyé tant que vous ne demandez rien ; *Arrêter* interrompt une réponse, *Réessayer* redemande. Sous chaque réponse, les tokens envoyés et reçus, comptés par le fournisseur (estimés s'il ne les compte pas), et ce qu'elle a coûté ; le menu des modèles donne le prix de chacun, par million de tokens. Avec Ollama, les modèles se téléchargent depuis ce même menu (quelques bons modèles proposés, une barre de progression, *Arrêter*) et se suppriment de la machine avec la corbeille.
- **Modifier avec l'assistant** (`Ctrl+Maj+I`) : sélectionnez des lignes (ou rien, pour écrire du code au curseur) et dites ce qu'il faut changer. La modification s'affiche ligne par ligne, retirées et ajoutées, au fil de l'écriture ; *Accepter* (`Ctrl+Entrée`) la met dans le fichier en une seule étape, qu'une annulation défait, *Refuser* (`Échap`) laisse tout comme avant.
- **Corriger avec l'IA** (le bouton ✦ devant chaque problème du panneau *Problèmes*, ou la commande, le curseur sur la ligne) : les lignes du problème signalé par le serveur de langage et son message vont à l'assistant ; la correction s'affiche ligne par ligne, à accepter ou refuser.
- **Agent** (la bascule *Agent* sous la question, ou *Confier une tâche à l'agent* dans la palette) : il travaille seul dans le projet, une étape à la fois, avec n'importe quel fournisseur, les gratuits compris : il parcourt, lit et cherche dans les fichiers, les modifie et les écrit, et ne lance une commande (compilation, tests…) qu'avec votre accord, une fois ou pour toute la tâche. Chaque étape s'affiche dans le panneau, son résultat à un clic ; l'éditeur suit les fichiers qu'il change. Aucun chemin ne sort du projet, `.git` n'est pas touché, une commande s'arrête au bout de deux minutes. À la fin, les fichiers modifiés, avec leurs lignes ajoutées et retirées : gardez-les, ou annulez-en un, ou tous. *Arrêter* l'interrompt aussitôt, ses changements gardés pour la revue.
- **Actions IA sur le code** (clic droit dans l'éditeur, ou *Outils › IA*) : **expliquer** la sélection ou le fichier, écrire ses **commentaires de documentation**, écrire ses **tests**, le rendre **plus rapide** ou **plus simple**. Chaque modification est montrée ligne par ligne avant d'entrer, comme avec *Modifier avec l'assistant*.
- **Message de commit par l'IA** (le bouton ✦ à côté de *Valider* dans le panneau Git) : les changements indexés, ou tous, sont lus et le message est écrit dans la langue et le style de vos commits récents, prêt à relire.
- **AI Shell** (*Outils › IA › AI Shell*) : dites ce que vous voulez faire (« trouver les fichiers de plus de 100 Mo modifiés ce mois-ci ») et la commande pour votre système et votre shell est écrite. Avant qu'elle ne parte, VYRON dit ce qu'elle pourrait casser : fichiers supprimés récursivement, droits d'administrateur, travail non commité jeté, push forcé, script téléchargé exécuté, disque écrit, droits ouverts à tous, données supprimées d'une base, processus tués. Une commande risquée ne se lance qu'une fois coché que vous avez compris ; elle peut aussi aller dans le terminal sans être lancée. *Expliquer le terminal* envoie ses dernières lignes à l'IA, qui dit ce qui s'est passé et comment corriger l'erreur.
- **AI Review** (*Outils › IA › AI Review*) : vos changements non commités, ou toute la branche comparée à `main`, relus comme par un collègue : bugs, failles, cas oubliés, tests manquants, chaque remarque marquée importante, à corriger ou suggestion, et à un clic de sa ligne.
- **AI Translate** (clic droit, ou *Outils › IA › AI Translate*) : le fichier ou la sélection réécrit dans un autre de 28 langages, de façon idiomatique (types, bibliothèque standard, gestion des erreurs), ouvert dans un nouvel onglet à côté de l'original.
- **Suggestions en écrivant** (*Activer ou couper les suggestions de l'IA*, ou les préférences de l'assistant) : un instant après la dernière touche, le modèle propose la suite du code, en gris après le curseur ; `Tab` la prend, `Échap` l'écarte, et taper ce qu'elle propose garde le reste. Désactivées tant que vous ne les activez pas, puisque le texte autour du curseur part chez le fournisseur ; *Suggérer la suite (IA)* (`Alt+\`, `Ctrl+\` sur Mac) en demande une à tout moment.
- **Débogueur** (menu *Débogage*, `F5`) : un clic dans la marge (ou `F9`) pose un point d'arrêt, qui suit sa ligne quand le texte change. `F5` enregistre, compile ce qu'il faut (Cargo pour Rust, le compilateur C pour un fichier C ou C++) et lance le programme sous lldb-dap ou GDB (debugpy pour Python) ; il s'arrête aux points d'arrêt, la ligne s'allume dans l'éditeur, et le panneau *Débogage* montre les variables (à déplier), la pile d'appels (un clic montre un cadre) et la console : ce que le programme écrit, et des expressions à évaluer. Pendant l'arrêt, la valeur de chaque variable s'écrit au bout des lignes de la fonction qui l'utilisent (une structure par ses champs : `a = {x = 1, y = 2}`). `F10`, `F11` et `Maj+F11` avancent pas à pas (principal, détaillé, sortant), `F6` met en pause, `Maj+F5` arrête, `Ctrl+Maj+F5` relance.
- **Aperçu Markdown** (`Ctrl+Maj+V`, ou le bouton en haut à droite d'un fichier `.md`) : le document mis en page à côté de son texte, à jour pendant la frappe : titres, listes, tâches, citations et notes de GitHub (`> [!TIP]`), tableaux, texte barré, blocs de code aux couleurs de leur langage. Il suit le curseur ; un double-clic sur un passage y amène le curseur ; les liens ouvrent le navigateur, un autre fichier ou un titre du document.
- **Des pauses** : VYRON compte le temps de travail et propose une pause (toutes les 50 minutes par défaut, pendant 5 minutes, réglables dans *Préférences → Confort*) ; pendant la pause, un cercle de respiration et un compte à rebours. Toutes les 20 minutes, un rappel de regarder au loin 20 secondes pour reposer les yeux. Un moment sans rien toucher compte comme une pause.
- **Un écran d'accueil** avec de grandes tuiles (nouveau fichier, ouvrir un dossier, ouvrir un fichier, commandes), les dossiers récents, les thèmes et quelques astuces.
- **Le logo** : un V dans un hexagone, du cyan au rose, sur une tuile de nuit éclairée de violet et de turquoise ; c'est aussi l'icône de la fenêtre.

### Naviguer et chercher

- **Aller au fichier** (`Ctrl+P`) : quelques lettres du nom suffisent, et le nom du fichier compte plus que son dossier. La liste du projet est lue sur un fil à part, sans jamais bloquer la fenêtre.
- **Aller à la ligne** (`Ctrl+G`) : `120`, ou `120:8` pour la colonne.
- **Rechercher et remplacer** (`Ctrl+F`, `Ctrl+Alt+F`) : une barre au-dessus du code, chaque occurrence éclairée, un compteur (« 3 sur 17 »), la casse, les mots entiers et les expressions régulières en option (`fn (\w+)` remplacé par `pub fn $1` ; une expression mal écrite dit pourquoi), `Entrée` et `Maj+Entrée` pour passer de l'une à l'autre, `F3` et `Maj+F3` depuis le code. *Tout remplacer* s'annule en une fois.
- **Rechercher dans le projet** (`Ctrl+Maj+F`) : chaque fichier est lu sur un fil à part (jusqu'à 5 000 lignes trouvées, sans les fichiers binaires, ceux de plus de 4 Mo ni les dossiers exclus), avec les mêmes options, expressions régulières comprises (ligne par ligne). Les résultats sont groupés par fichier, et un clic ouvre le fichier à la bonne ligne.
- **Remplacer dans le projet** (`Ctrl+Maj+H`, ou la flèche à côté du champ) : chaque correspondance s'affiche barrée, suivie de ce qu'elle devient (`$1` compris). *Tout remplacer* demande d'abord ; un bouton sur chaque fichier ne remplace que dans celui-ci. Les fichiers ouverts changent dans l'éditeur, en une seule étape à annuler ; les autres sont écrits tout de suite, dans leur encodage et leurs fins de ligne. Les fichiers ouverts avec des modifications sont cherchés tels qu'ils sont dans l'éditeur.
- **Les lignes** : commenter ou décommenter (`Ctrl+/`, dans le langage du fichier), dupliquer (`Ctrl+Maj+D`), monter ou descendre (`Alt+↑`, `Alt+↓`), supprimer (`Ctrl+Maj+K`).
- **Transformer** (menu Édition ou palette) : trier les lignes de A à Z ou de Z à A, supprimer les lignes en double, joindre les lignes, passer en majuscules ou en minuscules, retirer les espaces de fin de ligne. Sans sélection, le tri porte sur tout le fichier et la casse sur le mot du curseur ; chaque curseur compte, et une seule annulation défait le tout.
- **Repliage** : une flèche dans la marge replie un bloc (le corps d'une fonction, d'une classe, d'une boucle…) sous sa première ligne ; avec des accolades, celle qui ferme se replie avec lui (`fn main() { ⋯ }`). `Ctrl+Maj+[` replie le bloc du curseur, `Ctrl+Maj+]` le déplie (`Cmd+Alt+[` et `Cmd+Alt+]` sur macOS) ; *Tout replier* et *Tout déplier* sont dans *Édition › Repliage*. Les flèches passent par-dessus un bloc replié, et aller à une ligne qu'il cache le déplie.
- **Défilement collant** : en faisant défiler, les premières lignes des blocs où l'on se trouve (`impl`, fonction, boucle…) restent en haut de l'éditeur, un en-tête écrit sur plusieurs lignes par sa première (`pub fn show(`) ; un clic y mène. Un saut lointain (aller à la ligne, une recherche) amène la ligne au milieu de la vue. Se désactive dans les réglages (`editor.sticky_scroll`).
- **Plusieurs curseurs** : `Ctrl+D` sélectionne le mot, puis ajoute un curseur à chacune de ses occurrences suivantes ; `Ctrl+Maj+L` les prend toutes. `Alt+clic` ajoute ou retire un curseur, `Ctrl+Alt+↑` et `Ctrl+Alt+↓` en ajoutent au-dessus ou en dessous, `Alt+Maj+glisser` sélectionne une colonne, `Échap` revient à un seul. Tout ce qu'on tape, efface, colle (une ligne par curseur quand le nombre correspond), commente ou indente se fait à chaque curseur, et s'annule en une fois. Le menu *Sélection* rassemble tout cela.

### Git dans l'éditeur

- **Dans la marge** : une barre verte pour les lignes ajoutées, bleue pour les lignes modifiées, un triangle rouge là où des lignes ont été supprimées. Le survol donne une explication ; un clic ouvre une carte avec les anciennes lignes, un bouton pour les remettre, et toutes les différences. `Alt+F5` et `Alt+Maj+F5` sautent d'un changement à l'autre.
- **L'auteur de la ligne** : au bout de la ligne du curseur, qui l'a changée en dernier, quand, et le message du commit (« Ada, il y a 3 jours · Corrige l'analyseur ») ; une ligne modifiée depuis affiche « Vous, pas encore validé ». Le survol donne le commit, l'adresse et la date. Git n'est interrogé qu'une fois par commit, et les lignes sont suivies à travers ce que vous tapez. *Préférences → Éditeur → Auteur de la ligne* l'éteint.
- **La vue Git** (`Ctrl+Maj+G`) : la branche avec ce qui est en avance (↑) et en retard (↓), les fichiers indexés et les autres. `+` indexe, `−` retire de l'index, la flèche annule les changements (après une question). Un clic montre les différences, un double clic ouvre le fichier. On écrit le message, `Ctrl+Entrée` valide (tout, quand rien n'est indexé) ; *Modifier la dernière validation* est à une case de là. Le bouton `?` explique chaque étape.
- **Les branches** : un clic sur la branche dans la barre d'état les liste, ici et sur les dépôts distants ; tapez un nom qui n'est pas encore une branche, et elle est créée. **Synchroniser** : récupérer, tirer et pousser depuis l'en-tête de la vue Git ou la palette, sur un fil à part ; une branche qui ne suit encore rien est poussée vers le dépôt distant, et le suit ensuite. Git garde vos identifiants, comme dans un terminal.
- **Dans l'explorateur** : chaque fichier porte sa lettre (M modifié, A ajouté, U nouveau, D supprimé) et sa couleur ; un dossier montre un point quand quelque chose a changé dedans.
- Rien à installer : VYRON utilise le `git` déjà présent sur l'ordinateur, et propose de créer un dépôt quand le dossier n'en a pas.

### Le terminal

- **Votre propre shell** (bash, zsh, fish, PowerShell…), ouvert dans le dossier du projet, dans le panneau du bas : `` Ctrl+` `` le montre ou revient au code, `` Ctrl+Maj+` `` en ouvre un autre en onglet (sur un clavier sans accent grave, la touche sous Échap suffit). Couleurs, gras, italique, programmes plein écran (vim, htop, less), souris pour les programmes qui la demandent : un terminal complet, avec le moteur d'Alacritty.
- `Ctrl+C` copie la sélection, ou arrête le programme quand rien n'est sélectionné ; `Ctrl+V` colle. Double clic : un mot ; triple clic : la ligne. La molette ou `Maj+Page haut` remontent l'historique (10 000 lignes) ; un bouton ramène en bas.
- **`Ctrl+clic`** sur `src/main.rs:12:5` dans la sortie d'un compilateur ouvre le fichier à cette ligne ; sur une adresse, le navigateur.
- *Lancer la sélection dans le terminal* envoie les lignes choisies dans l'éditeur. Quand le shell se termine, `Entrée` en relance un. Le bouton `?` résume tout cela.

### Les tâches

- **Ce que le projet sait faire**, lu dans ses fichiers : `Cargo.toml` (build, check, test, run, clippy, fmt), les scripts de `package.json` (lancés avec npm, pnpm, yarn ou bun, d'après le fichier de verrouillage), les cibles d'un `Makefile`, les recettes d'un `justfile`, `go.mod`.
- `Ctrl+Maj+B` compile ; *Lancer les tests* lance les tests ; *Lancer une tâche…* les liste toutes, à choisir en tapant quelques lettres ; *Relancer la dernière tâche* relance la dernière.
- Chaque tâche tourne dans son propre onglet de terminal, à son nom, dans le dossier du projet ; la relancer remplace cet onglet au lieu d'en empiler de nouveaux. `Ctrl+clic` sur `fichier:ligne` dans sa sortie ouvre l'endroit.
- Vos propres tâches s'écrivent dans `.vyron/tasks.toml`, avant les autres ; une tâche du groupe `build` ou `test` devient celle de `Ctrl+Maj+B` ou des tests :

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run ou other
```

### 70 langages

Chaque fichier est coloré selon son langage, reconnu par son extension ou son nom (`Dockerfile`, `CMakeLists.txt`, `Jenkinsfile`, `.env.local`) : Rust, Python, JavaScript, TypeScript, C, C++, C#, Java, Kotlin, Scala, Groovy, Go, Swift, Objective-C, Dart, PHP, Ruby, Crystal, Elixir, Erlang, Haskell, Elm, OCaml, F#, Gleam, Clojure, Lisp (Common Lisp, Scheme, Racket, Emacs Lisp), Lua, Zig, Odin, Nim, Mojo, Julia, R, Perl, Fortran, Pascal, Ada, COBOL, Visual Basic, Haxe, Solidity, assembleur, VHDL, Verilog, SQL, Prisma, GraphQL, Protocol Buffers, HTML, XML, SVG, Vue, Svelte, Astro, CSS, Markdown, LaTeX, JSON, YAML, TOML, INI et `.env`, Dockerfile, Makefile, CMake, Nix, Terraform (HCL), Shell, PowerShell, Batch, Vim script, HTTP, RYTHME — et, pour les jeux, **GDScript** (Godot), **GLSL** (et les shaders de Godot), **HLSL** (Unity, Unreal) et **WGSL** (WebGPU). Mots-clés, types, fonctions et leurs paramètres, chaînes avec leurs interpolations, commentaires sur plusieurs lignes, attributs et décorateurs ont chacun leur couleur, et `Ctrl+/` commente une ligne à la manière du langage. Un bloc de code Markdown prend les couleurs de son langage.

### Les serveurs de langage

Un serveur de langage lit votre code comme le compilateur. VYRON en lance un pour chaque projet, dès que vous ouvrez un fichier : rust-analyzer pour Rust, Pyright pour Python, clangd pour C et C++, gopls pour Go, typescript-language-server pour JavaScript et TypeScript, et une vingtaine d'autres (Java, C#, Kotlin, Swift, PHP, Ruby, Dart, HTML, CSS, JSON, YAML, TOML, Bash, Markdown, Rythme…).

- **Erreurs en direct** : une vague sous le texte, le message au bout de la ligne, le compte dans la barre d'état. Le panneau *Problèmes* (`Ctrl+Maj+M`) les classe par fichier ; un clic y mène. `F8` va au problème suivant.
- **Suggestions** pendant que vous tapez (ou `Ctrl+Espace`), avec la documentation à côté ; `Entrée` ou `Tab` insère, et le premier paramètre est sélectionné pour être remplacé. La signature de l'appel s'affiche sur `(`.
- **Aller à la définition** : `F12` ou `Ctrl+clic`. **Toutes les utilisations** : `Maj+F12`. **Renommer partout** : `F2`. **Mettre en forme** : `Maj+Alt+F`, ou à chaque enregistrement (*Mettre en forme à l'enregistrement* dans les préférences ; sans serveur prêt, le fichier est enregistré tel quel). **Aide du symbole** : laisser la souris sur un nom, ou `Ctrl+I`.
- **Aller au symbole** (`Ctrl+R`) : les fonctions, types, champs… du fichier, dans son ordre et en retrait ; tapez quelques lettres, `Entrée` y va.
- **Plan** (*Affichage › Afficher le plan*, dans le panneau de droite) : les fonctions, types, champs… du fichier en arbre, chacun avec son icône et sa ligne ; celui du curseur est surligné et reste visible, un clic y mène. Il est redemandé au serveur de langage quand la frappe marque une pause. Le fil d'Ariane se termine par les symboles où se trouve le curseur (`shop.py › Basket › add`), et un clic sur l'un d'eux y mène aussi.
- **Actions de code** (`Ctrl+.`) : ce que le serveur propose au curseur ou pour la sélection, les corrections des problèmes d'abord : importer un nom, ajouter un `;` manquant, extraire une fonction, organiser les imports… Ses modifications sont appliquées, en une étape à annuler dans chaque fichier.
- **Revenir en arrière, aller en avant** (`Alt+←`, `Alt+→` ; `Ctrl+-`, `Ctrl+Maj+-` sur macOS ; ou les boutons latéraux de la souris) : après une définition, un symbole, une ligne, un autre fichier, un clic plus bas, retour là où était le curseur. Taper du texte n'est pas un saut.
- Si le serveur d'un langage n'est pas installé, la barre d'état le dit ; un clic montre quoi installer, avec la commande à copier ou à lancer directement dans le terminal.

### Les extensions

- **Le panneau Extensions** (l'icône de pièce de puzzle, ou *Outils › Extensions*) : celles installées, chacune avec ses permissions, un interrupteur pour l'activer et un bouton pour la désinstaller ; puis le catalogue livré avec VYRON (casse des identifiants, Base64 / URL / HTML, statistiques du texte), qui s'installe en un clic, sans réseau.
- **Chaque extension est un module WebAssembly isolé dans un bac à sable Wasmtime** : ni fichiers, ni réseau, ni horloge, ni processus ; seulement ce que ses permissions accordent (lire ou modifier le texte de l'éditeur, lire les fichiers du projet, afficher un message), demandées avant l'installation. Un budget de calcul et de mémoire l'arrête si elle s'emballe.
- **Une empreinte SHA-256** de chaque extension est gardée à l'installation : modifiée ensuite sur le disque, ou copiée sans être installée, elle est désactivée et ne tourne plus tant qu'elle n'est pas réinstallée.
- **Ses commandes sont dans la palette**, sur la sélection, ou sur le mot du curseur.
- **Installer depuis un dossier** : un `extension.toml` et son `.wasm`. Le SDK Rust officiel (`crates/vyron-extension-sdk`, sans dépendance) et les extensions du catalogue (`extensions/`) servent d'exemples ; `scripts/build-extensions.sh` les compile.

### Code Timeline (phase 9, la première exclusivité)

`Ctrl+Alt+T` (ou clic droit sur un onglet ou un fichier de l'explorateur) ouvre l'histoire du fichier : les commits Git qui l'ont changé, même à travers ses renommages, et chaque enregistrement, gardé sur cet ordinateur (les 60 derniers par fichier ; *Préférences › Fichiers › Historique local* pour s'en passer). Tout est aligné sur une frise, avec la taille de chaque version au-dessus. Choisissez une version à la souris ou avec ← → pour voir ce qui a changé depuis, ou depuis la précédente ; « Remettre cette version » la replace dans l'éditeur, en une étape qu'Annuler retire.

### Dependency Guardian

`Ctrl+Alt+G` (ou *Outils › Dependency Guardian*) lit les manifestes du projet et leurs fichiers de verrouillage — Cargo (espaces de travail compris), npm, Python (`requirements.txt`, `pyproject.toml`, Poetry, uv) et Go — et liste chaque dépendance avec la version vraiment utilisée ; un clic sur son nom ouvre le manifeste à sa ligne. « Vérifier en ligne » demande aux registres (crates.io, npm, PyPI, le proxy Go) leur dernière version et à [OSV.dev](https://osv.dev) les vulnérabilités connues des versions utilisées, avec leur gravité et la version qui les corrige. Seuls les noms et les versions partent, jamais le code. Une mise à jour qui peut casser le code (`1.x` → `2.0`, `0.3` → `0.4`) est en orange. **Exporter le SBOM** écrit `sbom.cdx.json`, la nomenclature logicielle au format **CycloneDX 1.6** : chaque dépendance avec son package URL (`pkg:cargo/…`, `pkg:npm/…`, `pkg:pypi/…`, `pkg:golang/…`) et, après une vérification, ses vulnérabilités connues avec leur correctif — prête pour Dependency-Track, GitHub, GitLab ou Grype, et pour ce que demande le Cyber Resilience Act européen.

### Code Radar

`Ctrl+Alt+R` (ou *Outils › Code Radar*) lit tout le projet et rassemble les notes laissées dans les commentaires — `TODO`, `FIXME`, `HACK`, `XXX`, `BUG` — avec qui les a écrites et quand, d'après `git blame` ; « Les plus anciennes » les trie de la plus oubliée à la plus récente. Le mot doit ouvrir le commentaire (`// TODO: …`, `# FIXME …`) : une citation au milieu d'une phrase ou dans une chaîne ne compte pas. L'onglet **Secrets** cherche les clés et jetons oubliés dans le code (AWS, GitHub, GitLab, Slack, Stripe, Google, OpenAI, Anthropic, Hugging Face, npm…), les clés privées, les mots de passe dans une adresse ou en clair ; seuls leurs premiers caractères sont affichés, et un secret dans un fichier suivi par Git est signalé : il est dans l'historique, il faut le révoquer.

### Hotspots

*Outils › Hotspots* dessine le projet comme une carte de chaleur : chaque fichier de code y est aussi grand que son nombre de lignes, et aussi rouge qu'il a été changé souvent dans Git pendant la période choisie (30 jours, 90 jours, un an). Les fichiers sont regroupés par dossier (par crate ou par paquet dans un espace de travail). « À regarder d'abord » classe ceux qui sont à la fois gros et souvent modifiés : là où les bugs se cachent, et le code à simplifier et à tester en premier. Un clic ouvre le fichier.

### Project Graph

`Ctrl+Alt+P` (ou *Outils › Project Graph*) lit le code — `mod` et `use` en Rust (d'une crate de l'espace de travail à l'autre aussi), `import`, `export … from` et `require` en JavaScript et TypeScript, `import` et `from … import` en Python, les paquets du module en Go, `#include "…"` en C et C++ — et dessine le projet en graphe : chaque fichier est un point, aussi gros que ses lignes, coloré selon son dossier, relié aux fichiers qu'il utilise. Les forces le disposent toutes seules ; on glisse pour se déplacer, on zoome à la molette. Choisir un fichier (clic ou recherche) montre ce qu'il utilise et qui l'utilise ; un double-clic l'ouvre. « Dossiers » regroupe le graphe par dossier. Les cycles d'imports (en JavaScript, TypeScript, Python, Go et C, là où ils posent problème) sont listés et dessinés en rouge.

### Project Memory

`Ctrl+Alt+M` (ou *Outils › Project Memory*) garde ce que l'équipe doit savoir du projet : des notes, des décisions et des points d'attention, pour tout le projet ou épinglés à une ligne du code (`Ctrl+Alt+K` épingle une note à la ligne du curseur). Une entrée épinglée s'affiche au bout de sa ligne ; un clic l'ouvre. Elle suit sa ligne quand on écrit au-dessus, et la retrouve par son texte quand le fichier a changé ailleurs. Tout est écrit dans `.vyron/memory.json`, lisible, à committer pour le partager ; le fichier est relu quand il change (après un `git pull`). L'assistant et l'agent lisent les décisions et les points d'attention avant de répondre.

### Visual Pipeline

*Outils › Visual Pipeline* lit l'intégration continue du projet — les workflows de GitHub Actions (et ceux de Forgejo et Gitea, écrits de la même façon) et `.gitlab-ci.yml` — et la dessine en graphe : chaque job est une carte, avec où il s'exécute et sa matrice (`×5`), reliée aux jobs qu'il attend (`needs`, ou les stages de GitLab, une colonne par stage). Choisir un job montre ses étapes, sa condition (`if`, `rules`), le workflow qu'il appelle ; « Ouvrir dans le fichier » va à sa ligne.

Pour un dépôt GitHub, la fenêtre montre aussi la dernière exécution du workflow sur la branche courante : son état, son commit, un lien vers GitHub, et sur chaque carte l'état du job (le pire des exécutions de sa matrice) et sa durée ; le panneau du job liste chaque exécution avec un lien vers son journal. Tant qu'elle tourne, elle est relue toutes les 30 secondes. Les dépôts publics se lisent sans rien configurer ; pour un dépôt privé, définissez `GITHUB_TOKEN` (ou `GH_TOKEN`) avant de lancer VYRON.

### Regex Lab

*Outils › Regex Lab* essaie une expression régulière pendant que vous l'écrivez, sur la sélection ou le fichier ouvert (ou tout texte collé) : les correspondances sont surlignées dans le texte, chacune est listée avec sa ligne, sa colonne et ses groupes (nommés ou non, et ceux qui n'ont pas participé), et un remplacement (`$1`, `${nom}`) est prévisualisé sur tout le texte. Les options `i`, `m`, `s` et `x` sont des boutons. L'onglet *Explication* lit l'expression morceau par morceau, en mots (« groupe capturé n° 1 « year » : exactement 4 fois : un chiffre ») ; l'onglet *Code* l'écrit pour Rust, JavaScript et Python, prête à copier. *Chercher dans le fichier* la confie à la barre de recherche, options comprises. La syntaxe est celle de la recherche de VYRON (la crate `regex`) : ni lookaround ni référence arrière, en échange d'une recherche en temps linéaire, quel que soit le texte.

### Client HTTP

Les fichiers `.http` et `.rest` — le format de REST Client et des IDE de JetBrains — sont colorés, et chaque requête a une pastille **Envoyer** au bout de sa ligne (ou `Ctrl+Alt+Entrée` au curseur). La réponse s'affiche dans l'onglet **HTTP** du panneau du bas : son état, sa durée et sa taille, le corps (JSON indenté et coloré), les en-têtes, la requête telle qu'elle est partie ; elle se copie, s'ouvre dans un onglet, se renvoie, ou se copie en commande `curl`. Les requêtes envoyées restent dans une liste.

Les variables (`@hote = …`, `{{hote}}`) sont remplacées, comme les environnements de `http-client.env.json` (avec `http-client.private.env.json` par-dessus, pour les secrets à garder hors de Git ; `$shared` dans chacun), `{{$uuid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt 1 100}}`, `{{$processEnv NOM}}`, et un corps lu dans un fichier (`< ./corps.json`, ou `<@` pour remplacer ses variables). Une requête peut utiliser la réponse d'une autre, nommée par `# @name login` : `{{login.response.body.$.token}}`, `{{login.response.headers.Location}}`. Si elle n'a pas encore été envoyée, elle part d'abord.

### Code Tours

`Ctrl+Alt+O` (ou *Outils › Code Tours*) liste les visites guidées du projet : des parcours de son code, étape par étape, pour accueillir quelqu'un de nouveau ou expliquer comment marche une fonctionnalité. Suivre une visite ouvre le fichier de chaque étape, sélectionne sa ligne et montre dans une carte au-dessus de l'éditeur ce qu'il faut en savoir (en Markdown), avec la progression, *Précédente* et *Suivante*. Pour en écrire une, donnez-lui un titre, puis placez le curseur sur une ligne et ajoutez-la (`Ctrl+Alt+J`), avec un titre et une description ; une étape se modifie ou se supprime pendant la visite. Les visites sont écrites dans `.tours/`, au format de CodeTour (celles de `.vscode/tours/` s'ouvrent aussi), pour être partagées par Git ; chaque étape garde le texte de sa ligne, et la retrouve quand le code a bougé au-dessus.

### Performance Observatory

`Ctrl+Alt+E` (ou *Outils › Performance Observatory*) lance une commande du projet — sa compilation, ses tests, un script ; les tâches détectées sont proposées — et la mesure avec tous les processus qu'elle démarre, quatre fois par seconde : le processeur (en pourcentage d'un cœur) et la mémoire, dessinés en courbes pendant l'exécution, ce qui est lu et écrit sur le disque, et à la fin les opérations les plus coûteuses, avec leur temps de processeur, leur mémoire au plus et le moment où elles ont tourné (pour une compilation Rust, chaque `rustc` et la crate qu'il compile). Chaque exécution est comparée à la précédente de la même commande (`+12 %` de durée, `−5 %` de temps processeur…), et les exécutions de la session restent consultables. *Arrêter* interrompt la commande et tout ce qu'elle a lancé.

### Build Flow

`Ctrl+Alt+U` (ou *Outils › Build Flow*) dessine une compilation Rust sur une ligne de temps : chaque crate sur sa ligne, l'analyse en clair et la génération du code en foncé, les scripts de compilation en orange, et en dessous le nombre de crates compilées en parallèle (et celles prêtes, mais qui attendaient une tâche libre). Le **chemin critique** — la chaîne de crates qui décide de la durée totale — est entouré en rouge. Cliquer une crate montre ce qu'elle attendait, ce qu'elle a permis de lancer, la chaîne qui y mène et le temps passé à attendre une tâche libre. Des pistes disent comment compiler plus vite : la crate à découper, la génération du code qui domine, les scripts de compilation trop longs, les tâches de Cargo inoccupées. Compilez depuis la fenêtre (debug, release ou tests, avec `--timings`), ou ouvrez le dernier rapport de `cargo build --timings` du projet ou de son workspace.

### Parallel Workspaces

`Ctrl+Alt+W` (ou *Outils › Parallel Workspaces*) garde plusieurs branches du projet ouvertes côte à côte, chacune dans son propre dossier (un worktree de Git) : une fonctionnalité en cours, un correctif urgent, une relecture. Chaque espace de travail garde **ses propres onglets** : changer d'espace ouvre son dossier et rouvre les fichiers que vous y aviez, sans remiser ni tout recompiler — chaque dossier garde son propre `target/`. Sa carte dit ce qu'il contient : fichiers modifiés, commits d'avance et de retard, dernier commit. Tapez un nom de branche pour créer un espace (une nouvelle branche à partir de celle que vous choisissez, ou une branche existante), à côté du projet sous le nom `projet-branche`. Des fichiers pas encore enregistrés ? VYRON propose de les enregistrer avant de changer. Supprimer un espace efface son dossier ; la branche reste.

### Knowledge Map

`Ctrl+Alt+H` (ou *Outils › Knowledge Map*) montre qui connaît quelle partie du code, d'après les lignes que chacun a écrites ou changées dans Git — au bout d'un an, elles comptent moitié moins. Le projet est dessiné en carte, chaque fichier de la couleur de la personne qui le connaît le mieux, pâle quand ce savoir est partagé. À côté : le **bus factor** (combien de personnes devraient partir pour que plus de la moitié des fichiers ne soit plus connue de personne), les fichiers qu'une seule personne connaît, ceux dont le savoir est **parti** avec des personnes qui n'ont rien validé depuis six mois (entourés de rouge), et qui connaît le fichier ouvert dans l'éditeur : à qui demander. Cliquez une personne pour éclairer tout ce qu'elle connaît.

### Log Lens

`Ctrl+Alt+L` (ou *Outils › Log Lens*) rend un fichier de log lisible : chaque entrée avec son niveau, son heure et son message, que le log soit écrit en texte, en lignes JSON ou en paires `clé=valeur` ; les traces de pile restent avec l'entrée à laquelle elles appartiennent. Un histogramme montre les entrées dans le temps, colorées par niveau — un incident saute aux yeux ; cliquez une barre pour ne garder que sa période. Filtrez par niveau ou par texte, et regroupez les **messages semblables** : nombres, identifiants, adresses et valeurs entre guillemets mis de côté, les dix mille lignes d'un log deviennent les quelques messages qui se répètent, les plus fréquents d'abord. **Suivre** lit ce que le fichier gagne au fil de l'eau, comme `tail -f`. Une entrée s'ouvre dans l'éditeur à sa ligne. Log Lens ouvre le log de l'éditeur, ou trouve les fichiers `.log` du projet.

### Data Viewer

`Ctrl+Alt+D` (ou *Outils › Data Viewer*) montre un fichier CSV, TSV, JSON ou JSON Lines sous forme de tableau — des milliers de lignes défilent sans attendre. Le séparateur et l'en-tête sont devinés, chaque colonne reçoit son type (nombres, dates, oui/non, texte). Cliquez le nom d'une colonne pour la trier, les nombres comme des nombres (`1 200,50` et `1,200.50` compris), et voir ce qu'elle contient : cellules remplies, valeurs différentes, étendue, moyenne, répartition des nombres et valeurs les plus fréquentes. Filtrez les lignes par texte ; cliquez une cellule pour la lire en entier et la copier. Le JSON qui n'est pas un tableau s'affiche en arbre, chaque valeur avec son chemin (`$.server.hosts[1]`) à copier. Le GeoJSON montre les propriétés de ses éléments.

### Env Inspector

`Ctrl+Alt+V` (ou *Outils › Env Inspector*) met côte à côte les fichiers `.env` du projet — `.env`, `.env.local`, `.env.production`, `.env.example`… — et les variables que lit son code (Rust, JavaScript, TypeScript, Python, Go, Ruby, PHP, Java, C#, shell, Docker Compose). Il dit ce qui ne va pas, le plus grave d'abord : un `.env` que Git n'ignore pas, des clés de l'exemple absentes d'un fichier, des variables lues par le code et définies nulle part, des variables que plus aucun code ne lit, des `${RÉFÉRENCES}` vers rien, des clés définies deux fois, des guillemets jamais fermés. Chaque constat vient avec sa correction quand elle est sûre : ajouter le fichier à `.gitignore`, ajouter les clés manquantes avec les valeurs de l'exemple, créer un `.env.example` à partir des clés utilisées. Les secrets (clés, jetons, mots de passe) restent masqués tant que vous ne demandez pas à les voir ; cliquez une clé pour voir chacune de ses valeurs et chaque ligne de code qui la lit.

### Work Journal

`Ctrl+Alt+A` (ou *Outils › Work Journal*) tient le journal de vos journées, noté pendant que vous travaillez et gardé sur votre ordinateur — rien n'est envoyé nulle part. Chaque minute passée à modifier un fichier, chaque enregistrement, chaque tâche lancée, vos notes, et vos commits de Git (ceux signés de votre adresse, sur toutes les branches). Les quatre dernières semaines s'affichent en une barre par jour ; cliquez-en une pour voir son temps d'édition, sa première et sa dernière minute, les fichiers où vous avez passé le plus de temps, ses commits, ses tâches et ses notes, avec le nombre de jours d'affilée. Le point du jour est écrit pour vous — ce que vous avez fait la dernière fois, puis aujourd'hui avec vos notes — prêt à coller dans le canal de l'équipe ; *Copier la semaine* donne la semaine en Markdown. Décochez *Noter mon activité* pour arrêter, ou *Tout oublier* pour l'effacer.

### Code Playground

`Ctrl+Alt+X` (ou *Outils › Code Playground*) essaie un bout de code tout de suite, sans créer de projet ni de fichier — Python, JavaScript, TypeScript, Rust, Go, Ruby, PHP, shell, C, C++, Java, C#, Swift, Dart ou Rythme, avec le programme déjà installé sur l'ordinateur (la liste dit lesquels manquent). `Ctrl+Entrée` le lance : ce qu'il affiche, ses erreurs, son code de sortie et sa durée (et le temps de compilation) s'affichent à côté, et les lignes visées par les erreurs sont surlignées dans le code. Donnez-lui une entrée à lire, laissez-le se relancer à chaque modification, arrêtez-le s'il dure trop (durée maximale au choix ; les programmes qu'il a lancés s'arrêtent aussi). Ouvert avec du texte sélectionné, il reprend ce texte et son langage ; *Ouvrir dans un onglet* fait de l'essai un document. Chaque langage garde son dernier essai d'une fois sur l'autre.

### Unicode Guard

`Ctrl+Alt+I` (ou *Outils › Unicode Guard*) lit tout le projet à la recherche des caractères qui ne sont pas ce qu'ils paraissent. Les contrôles bidirectionnels (*Trojan Source* : le code affiché n'est pas celui qui s'exécute) sont critiques ; les caractères invisibles (espace sans chasse, liants, trait d'union conditionnel…) et les lettres cyrilliques ou grecques glissées dans un mot latin (un `а` cyrillique dans `pаssword`) sont élevés ; les espaces insécables ou typographiques et les caractères de contrôle sont faibles. Chaque trouvaille montre sa place, son point de code et son nom, et sa ligne avec le caractère rendu visible ; un clic ouvre le fichier à cet endroit. *Corriger* retire le caractère ou écrit la bonne lettre ou une espace ordinaire, pour une trouvaille, un fichier ou toutes ; les fichiers ouverts avec des modifications non enregistrées ne sont pas touchés. Le texte écrit en cyrillique ou en grec, l'indicateur d'ordre des octets en début de fichier et les emojis composés ne sont pas signalés.

### Test Radar

`Ctrl+Alt+Q` (ou *Outils › Test Radar*) lance les tests du projet avec la commande qu'il trouve (`cargo test`, `pytest`, `go test`, Jest, Vitest) ou la vôtre, et les lit pendant qu'ils passent. Chaque exécution est gardée sur votre ordinateur (les 60 dernières) : une frise les montre, en vert ce qui a réussi et en rouge ce qui a échoué, et chaque test a son historique en pastilles. Il signale le test qui **vient de casser**, celui qui est **instable** (il a réussi et échoué sur le même code — même commit, mêmes modifications — ou change sans cesse) et les **plus lents** (durée médiane, avec pytest, Go, Jest et Vitest). Choisissez un test pour voir combien de fois il a échoué et son dernier échec ; un clic sur un `fichier:ligne` de l'échec l'ouvre dans l'éditeur. Si la commande ne donne aucun test (le projet ne compile pas), la fin de sa sortie s'affiche.

### Color Studio

`Ctrl+Alt+C` (ou *Outils › Color Studio*) rassemble en une palette toutes les couleurs écrites dans le code du projet : `#hex`, `rgb()` et `hsl()` dans les feuilles de style, les composants (Vue, Svelte, JSX…) et le code, et `from_rgb()` en Rust ; les identifiants comme `#main` et les numéros de ticket comme `#123` ne sont pas pris pour des couleurs. Triez la palette par emploi ou par teinte ; choisissez une couleur pour voir où elle est écrite (un clic ouvre le fichier), sa valeur en hex, rgb et hsl à copier, et son contraste sur blanc, sur noir ou avec une autre couleur de la palette, noté **AAA**, **AA**, **AA gros texte** ou **échec** selon les WCAG. Les couleurs **presque pareilles** (ΔE sous 3 : l'œil ne les distingue pas) sont signalées et se fusionnent en un clic, chacune réécrite comme elle l'était ; les valeurs qu'une **variable CSS** nomme déjà peuvent s'écrire `var(--nom)` dans les feuilles de style. L'onglet **Contraste** liste les règles CSS qui écrivent du texte sur un fond (variables résolues), la plus difficile à lire d'abord, avec un aperçu. *Copier la palette en variables CSS* donne un `:root { … }`. Les fichiers ouverts avec des modifications non enregistrées ne sont pas touchés.

### Changelog Writer

`Ctrl+Alt+Y` (ou *Outils › Changelog Writer*) lit les commits depuis la dernière étiquette Git (ou celle que vous choisissez, ou depuis le premier commit) et les range dans les parties d'un journal des modifications : changements incompatibles, ajouts, corrections, performances, changements, retraits, sécurité, dépréciations, documentation, dépendances. Les commits conventionnels (`feat:`, `fix(portée):`, `feat!:`, `BREAKING CHANGE`) sont compris ; les autres sont rangés d'après leur premier mot, en français, en anglais ou en espagnol (*Ajoute…*, *Fix…*, *Elimina…*) ; la maintenance (tests, CI, tâches) est laissée de côté sauf si vous la cochez. Décochez un commit pour l'écarter. La **prochaine version** est déduite selon le versionnage sémantique (quelque chose casse : majeure, ou mineure avant 1.0 ; des nouveautés : mineure ; des corrections : correctif) et reste modifiable. Le Markdown suit *Keep a Changelog*, avec la portée en gras, des liens vers les commits et les tickets cités (`#12`) sur GitHub, GitLab ou Codeberg, et les contributeurs ; copiez-le, ou ajoutez-le en haut de `CHANGELOG.md` (sous une partie *Unreleased* s'il y en a une).

### Repo Weight

*Outils › Repo Weight* (ou la palette de commandes) montre ce qui alourdit le dépôt Git en comptant **tout l'historique** : un fichier supprimé il y a deux ans est encore téléchargé par chaque clone. Vous voyez ce que prend `.git`, ce que prennent toutes les versions de tous les fichiers, ce que pèsent encore les fichiers supprimés, les objets non compressés ; puis les fichiers les plus lourds avec toutes leurs versions, le commit qui les a ajoutés et celui qui les a supprimés (filtres : supprimés, binaires, générés), et le poids de chaque type de fichier et de chaque dossier. Les **conseils** disent quoi faire et ce que cela peut faire gagner : réécrire l'historique pour les gros fichiers supprimés (`git filter-repo`), retirer un `node_modules` ou un `target` commité, mettre les gros binaires dans Git LFS, retirer de l'index ce que `.gitignore` exclut, compresser les objets avec `git gc` — qui se lance depuis la fenêtre et dit ce qu'il a gagné. Les commandes qui réécrivent l'historique se copient, elles ne sont jamais lancées pour vous.

### Port Monitor

*Outils › Port Monitor* (ou la palette de commandes) liste les ports TCP qui écoutent sur cet ordinateur, avec le processus derrière chacun (nom, pid, ligne de commande, dossier, mémoire, depuis quand il tourne) et ce qui y répond en HTTP (statut, serveur, titre de la page : Vite, Next.js, nginx…). Les ports du projet — lancés dans son dossier ou depuis VYRON — viennent en premier ; ceux **ouverts au réseau**, et pas seulement à cet ordinateur, sont signalés. Les ports que les fichiers du projet demandent (`.env`, `docker-compose.yml`, scripts de `package.json`, `vite.config`, `application.properties`, `launchSettings.json`…) sont comparés à ceux déjà pris : un **conflit** dit quel processus tient le port, ouvre la ligne qui le demande et trouve le prochain port libre (copié). Ouvrez un port dans le navigateur, copiez son adresse, arrêtez son processus (après confirmation). En direct, la liste se met à jour toute seule. Linux lit `/proc`, macOS `lsof`, Windows `netstat`.

### Database Studio

*Outils › Database Studio* (ou la palette de commandes) ouvre les bases de données du projet sans quitter l'éditeur : les fichiers **SQLite** qu'il trouve dans le projet (par leur en-tête, quel que soit leur nom) et les adresses `postgres://` de ses fichiers `.env`, ou toute base que vous saisissez — un fichier, ou un serveur **PostgreSQL**. À gauche, les tables et les vues avec leur nombre de lignes. **Données** : les lignes par pages de 200, filtrées par une condition `WHERE`, triées en cliquant une colonne ; double-cliquez une cellule pour la modifier, cliquez le numéro d'une ligne pour la supprimer, puis appliquez le tout **en une seule transaction** — le SQL est montré avant, et rien n'est fait à moitié si la base refuse (clé étrangère, contrainte). **Structure** : colonnes, types, clés primaires et étrangères, index. **SQL** : un éditeur avec historique (`Ctrl+Entrée`), plusieurs requêtes d'un coup, les résultats exportés en CSV, JSON ou `INSERT`, et le **plan d'exécution** avec les tables lues en entier signalées. **Relations** : le schéma des tables et de leurs clés étrangères. L'**IA** écrit le SQL à partir d'une phrase (avec le schéma de la base), explique une requête, dit pourquoi elle est lente et quel index créer. La **lecture seule** est cochée par défaut, pour regarder une base de production sans risque ; une requête qui toucherait toutes les lignes (`UPDATE` ou `DELETE` sans `WHERE`) ou détruirait des données (`DROP`, `TRUNCATE`) demande une confirmation. Les mots de passe sont masqués partout où une adresse est montrée.

### Security Scanner

*Outils › Security Scanner* (ou la palette de commandes) cherche les failles du code du projet, avec des règles pour Python, JavaScript et TypeScript, PHP, Ruby, Go, Rust, Java, Kotlin, C#, les gabarits HTML, les Dockerfile, les fichiers `.env` et les workflows GitHub Actions : **injections** (SQL construit à partir de chaînes, commandes passées à un shell, `eval`), HTML écrit sans échappement (XSS), **désérialisations** dangereuses (`pickle`, `yaml.load`, `BinaryFormatter`…), **cryptographie faible** (MD5, SHA-1, ECB, DES, RC4) et hasard prévisible pour des jetons, certificats TLS non vérifiés, **JWT** acceptés sans signature, CORS ouvert à tous, cookies sans `Secure`/`HttpOnly`, CSRF désactivé, chemins et adresses pris dans la requête (path traversal, SSRF, redirection ouverte), entités externes XML, `curl … | sh`, conteneurs en root ou non figés, titres de tickets injectés dans les workflows, et **secrets** écrits dans le code. **L'infrastructure en code** est lue aussi : dans Docker Compose et Kubernetes, conteneurs privilégiés, socket Docker monté, réseau ou processus de l'hôte partagés, root ou élévation de privilèges, bases publiées sur toutes les interfaces, images sans version et mots de passe en clair ; dans Terraform, entrées ouvertes à `0.0.0.0/0`, buckets et bases publics, chiffrement coupé ; dans GitHub Actions, permissions `write-all`, actions tierces non épinglées sur un commit, secrets affichés dans les journaux, et code d'une pull request récupéré par `pull_request_target`. Chaque problème donne sa **CWE** (un clic l'ouvre), sa catégorie de l'**OWASP Top 10** et comment le corriger ; un **score de A à F** résume le projet, les tests et exemples comptant moins, et la liste se filtre par gravité, catégorie, fichier ou règle. L'**IA** explique un problème dans son contexte (vrai problème ou faux positif) ou **propose un correctif**, montré en différences et appliqué seulement si vous le décidez. Le rapport s'enregistre en **SARIF** (`security.sarif`, pour GitHub Code Scanning, GitLab, Azure DevOps) ou se copie en Markdown. Un commentaire `nosec`, `NOSONAR` ou `vyron-ignore` ignore une ligne.

### Decoder

*Outils › Decoder* retire les couches d'encodage d'un texte collé, une à une et tout seul : encodage d'URL, **Base64** et Base64URL, hexadécimal, entités HTML, échappements Unicode (`\u0041`, `\x41`). Chaque couche se copie ou devient la nouvelle entrée, et le texte s'encode dans chacun de ces formats. Un **JSON Web Token** trouvé n'importe où dans le texte (un cookie, un en-tête `Authorization`, une URL) est lu : en-tête, revendications, dates, et ce qui ne va pas est signalé (pas de signature, expiré, pas encore valide, sans expiration, secret partagé entre services). Une **empreinte** est reconnue (MD5, NTLM, SHA-1, SHA-256, SHA-512, bcrypt, Argon2, scrypt, crypt, PBKDF2) avec ce qu'elle vaut pour garder des mots de passe, un nombre de 10 ou 13 chiffres se lit comme une date, et les MD5, SHA-1, SHA-256 et SHA-512 du texte sont calculés. Tout se calcule sur votre machine ; seul le bouton **Expliquer (IA)** envoie le texte au modèle, qui dit ce qu'il contient, s'il expose une information sensible et comment la protéger.

### Web Security Check

*Outils › Web Security Check* charge une fois l'adresse d'un site à vous, comme un navigateur, en suivant ses redirections ; rien d'autre qu'une visite ordinaire n'est envoyé, et cela marche sur `localhost` pendant le développement. Il vérifie **HTTPS** et la redirection depuis `http://`, **HSTS** et sa durée, la **Content-Security-Policy** et ses faiblesses (`'unsafe-inline'` sans nonce, `'unsafe-eval'`, sources trop larges, `object-src` laissé ouvert, Report-Only), la protection contre l'encadrement (`frame-ancestors` ou `X-Frame-Options`), `nosniff`, `Referrer-Policy`, `Permissions-Policy`, `Cross-Origin-Opener-Policy`, **CORS** (une origine inconnue est-elle acceptée, avec les identifiants ?), les drapeaux `Secure`, `HttpOnly` et `SameSite` de chaque **cookie** (plus strict pour les cookies de session) et les **versions** que le serveur dévoile. Un **score de A à F** résume le tout, et la **configuration qui corrige** s'écrit pour nginx, Apache, Caddy, Express (helmet) ou un fichier `_headers` (Netlify, Cloudflare Pages), le serveur étant deviné d'après la réponse. L'**IA** explique ce que chaque problème expose et dans quel ordre corriger. Vérifiez seulement des sites que vous gérez ou que vous avez le droit de tester.

### Secret History

*Outils › Secret History* lit **chaque commit de l'historique Git**, sur toutes les branches, et retrouve les clés, jetons et mots de passe qu'un commit a un jour ajoutés — surtout ceux **supprimés du code depuis**, qui vivent encore dans chaque clone et chaque fork et qu'il faut révoquer, pas seulement effacer. Chaque secret montre ce qu'il est (clé AWS, jeton GitHub, clé privée…), ses premiers caractères seulement, le fichier, la ligne et le commit qui l'a apporté (auteur, date, résumé) ; un clic l'ouvre s'il est encore dans le code. **L'IA** explique comment révoquer et remplacer chaque clé auprès de son service et vérifier ses journaux, et le **plan de nettoyage** (`git filter-repo --replace-text`, puis un push forcé) se copie en un clic.

### Threat Model

*Outils › Threat Model* fait le travail d'un atelier de sécurité en une minute : VYRON résume le projet — langages, manifestes, conteneurs, **routes** servies (Express, Flask, FastAPI, Django, Spring, Laravel, actix, Rocket, Go…), fichiers qui touchent l'authentification, les sessions, les envois de fichiers, le système ou la cryptographie, et ce qu'a trouvé le Security Scanner — avec les **valeurs secrètes masquées**, et **l'IA** écrit son modèle de menaces **STRIDE** : chaque menace avec sa partie du système, sa gravité et une **défense** concrète, menant à sa ligne quand un fichier est nommé. Une grille montre les six familles (un clic en isole une), ce qui a été envoyé se relit, et **THREAT_MODEL.md** s'enregistre comme liste de contrôle de l'équipe.

### Game Studio

*Outils › Game Studio* reconnaît le moteur du projet — **Godot**, **Bevy**, **macroquad**, **LÖVE**, **Phaser**, **Pygame**, **Unity** ou **Unreal** — et lance le jeu dans le terminal d'un bouton (ou ouvre l'éditeur du moteur). Les **scènes** d'un projet Godot se lisent en arbre de nœuds, avec leur type, leur script (un clic l'ouvre) et les scènes qu'elles instancient ; les actions de jeu de `project.godot` sont listées. Les **assets** — images, sons, modèles 3D, polices, cartes — s'affichent avec leur poids, leurs pixels et une vignette ; ceux dont le nom n'apparaît dans aucun script ni aucune scène sont signalés **inutilisés**. L'**animateur de sprite sheet** joue une planche une fois ses colonnes et ses lignes indiquées, à la vitesse choisie, sans lancer le jeu. **Nouveau jeu** écrit un petit jeu de plateforme complet (courir, sauter, attraper des étoiles) pour Godot 4, macroquad, LÖVE, Phaser 4 avec Vite ou pygame-ce, prêt à lancer, et l'ouvre. Le **game designer IA** connaît le moteur, les scènes, les scripts et les assets : décrivez une mécanique (un double saut, des ennemis qui patrouillent, un tableau des meilleurs scores) et il l'écrit dans le langage du moteur, enregistrée comme fichier du jeu en un clic ; il propose aussi des idées, améliore les sensations de jeu et planifie les niveaux.

### Neovim, si vous le voulez

VYRON a son propre éditeur et ne propose rien d'autre de lui-même. Mais si vous vivez dans Neovim, **Préférences › Neovim › Éditer avec Neovim** (ou `Ctrl+Alt+N`) remplace l'éditeur par **votre** Neovim, comme le fait Neovide :

- **Vos plugins, tous** : VYRON lance votre `nvim` (`nvim --embed`) avec votre configuration (`init.lua`, lazy.nvim, Telescope, LSP, Treesitter, cmp…), la même que dans Neovide et le terminal ; `NVIM_APPNAME` en choisit une autre. Les plugins ont le presse-papiers (`"+y`, `unnamedplus`) sans `xclip` ni `pbcopy`, et les événements `FocusGained` / `FocusLost`.
- **Fluide comme Neovide** : chaque fenêtre de Neovim est une grille à part (`ext_multigrid`) ; elle défile en glissant, se déplace en douceur quand la disposition change, et les fenêtres flottantes des plugins passent au-dessus avec une ombre (et la transparence de `winblend`).
- **Le curseur** : quatre coins tirés par des ressorts, ceux de devant plus vite : il s'étire en traînée ; effets `railgun`, `torpedo`, `pixiedust`, `sonicboom`, `ripple`, `wireframe`.
- **Compatible Neovide** : `g:neovide` est défini avant votre configuration, et les réglages `g:neovide_*` qu'elle donne s'appliquent (`neovide_scroll_animation_length`, `neovide_cursor_animation_length`, `neovide_cursor_trail_size`, `neovide_cursor_vfx_mode`, `neovide_floating_shadow`, `neovide_padding_*`, `neovide_scale_factor`, `neovide_fullscreen`, `neovide_hide_mouse_when_typing`…), comme `guifont` et le `config.toml` de Neovide (police, `neovim-bin`).
- **Tout ce que fait Neovide** : un Neovim déjà lancé ailleurs (`nvim --listen`, un socket ou `hôte:port`, comme `neovide --server` : quitter ne fait que s'en détacher), Neovim dans WSL sous Windows (`neovide --wsl`), les commandes `:NeovideFocus` et `:NeovideConfig` et l'API `neovide.quit` / `neovide.focus_window` / `neovide.set_ime`, `neovide_theme` (`auto` suit l'apparence de VYRON), `neovide_profiler`, `neovide_refresh_rate`, `neovide_no_idle`, `neovide_scroll_animation_far_lines`, `neovide_input_ime`, `'mousemoveevent'` pour les infobulles des plugins, et chaque famille de `guifont` et `guifontwide` en secours. Ce qu'egui ne sait pas encore dessiner : les ligatures, les emoji en couleur, le flou derrière les flottantes et la transparence de la fenêtre.
- **Dans VYRON** : l'explorateur ouvre les fichiers dans Neovim et suit son tampon courant, la barre d'état montre son mode, et fermer la fenêtre laisse Neovim demander quoi faire des tampons non enregistrés.

### De l'aide partout

- **`F1` ouvre le guide** : chaque fonction expliquée simplement, rubrique par rubrique (premiers pas, écrire, plusieurs curseurs, chercher, comprendre le code, Git, terminal, confort), avec les raccourcis tels qu'ils sont réglés sur votre ordinateur et un bouton « Essayer » sur chaque ligne.
- **Tous les raccourcis**, avec une recherche par nom ou par touche (« F2 », « renommer »).
- Des bulles d'aide sur les boutons, des explications dans les panneaux vides, des astuces sur l'écran d'accueil, et un rappel « F1 : aide » dans la barre d'état.

### Les couleurs du code

Le code est coloré pour 23 langages (Rust, Python, JavaScript / TypeScript, C / C++ / C#, Java, Kotlin, Swift, Dart, Go, PHP, Ruby, HTML, CSS, SQL, TOML, JSON, YAML, Markdown, shell, RYTHME…), en JetBrains Mono, avec **36 sortes de couleurs** : mots-clés qui déclarent et mots-clés qui dirigent, fonctions là où elles sont définies et là où elles sont appelées, méthodes, champs, paramètres, nouvelles variables, espaces de noms, constantes, nombres, échappements et interpolations dans les chaînes (`{nom}`, `${a}`, `$x`, `#{a}`, `%d`), documentation, `TODO` et liens dans les commentaires, macros, attributs, durées de vie, balises, et parenthèses colorées selon leur profondeur. Les commentaires, la documentation et les paramètres sont en italique. En Markdown, les blocs de code prennent les couleurs de leur langage.

Chaque thème peut changer chacune de ces couleurs dans sa table `[syntax]` (`keyword`, `function_definition`, `parameter`, `interpolation`, `bracket1`…).

À droite, une **minimap** montre tout le fichier avec le nom de ses sections (`// #region`, `// MARK:`, `#pragma mark`) : un clic ou un glissement y mène. Parenthèses, crochets, accolades et guillemets se ferment d'eux-mêmes (une sélection est entourée, Entrée entre deux accolades ouvre un bloc indenté). La parenthèse du curseur est encadrée avec celle qui lui répond, et les autres endroits du mot sous le curseur sont éclairés. Guides d'indentation, curseur qui glisse, panneaux qui coulissent. Chacun se désactive dans les préférences (*Les plus utilisés* rassemble les réglages qu'on change le plus).

### Les réglages

Les *Préférences* (`Ctrl+,`) ont des parties (apparence, éditeur, fichiers, explorateur, confort, disposition, raccourcis) et une recherche, et chaque réglage montre sa clé. Tout est aussi dans `settings.toml`, qui ne garde que ce qui diffère des valeurs par défaut ; un projet peut avoir les siens dans `.vyron/settings.toml`.

- **Imbrication des fichiers** (`${capture}`, `${basename}`, `${extname}`, `${dirname}`) : `Cargo.lock` sous `Cargo.toml`, `main.js` sous `main.ts`, les README et licences sous `README.md`. Les règles se modifient dans les préférences (`explorer.file_nesting.patterns`).

À chaque envoi, la CI vérifie la mise en forme, lance Clippy et les tests (dont des tests qui pilotent la fenêtre : clics, touches, frappe), puis compile VYRON pour **Linux (x86_64 et ARM), Windows et macOS (Apple silicon et Intel)**. Les programmes sont joints à l'exécution, dans *Actions → CI → Artifacts* ; la version Linux demande la glibc 2.39 ou plus récente (Ubuntu 24.04, Debian 13, Fedora 40 et après).

## Travailler depuis un téléphone uniquement

Modifiez un fichier sur github.com (ou dans l'app GitHub), puis faites un commit sur n'importe quelle branche.
Le reste est automatique :

1. **La CI** installe Rythme et Facile. Elle lance `facile check site` et `facile test site`, puis essaie l'export statique.
2. Si tout passe, la branche est **fusionnée dans `master` toute seule**. Une branche dont le nom commence par `wip/` est seulement testée.
3. **GitHub Pages** est publié depuis `master`.

### À faire une seule fois

- *Settings → Pages → Source* : **GitHub Actions**.

## Sur un ordinateur (facultatif)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # export statique dans dist/
```

© 2026 Maxime Nathan Lestage. Tous droits réservés : voir [LICENSE](LICENSE).
