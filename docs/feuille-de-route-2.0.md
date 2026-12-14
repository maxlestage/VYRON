# VYRON 2.0 : audit et feuille de route

Audit du 13 décembre 2026, sur le commit `56eee32` de la branche `logiciel`.

Ce document sert de cap. Il dit où en est VYRON, ce qu'il faut réparer avant d'ajouter quoi que ce soit, et dans quel ordre. Chaque séance de travail prend le premier point non coché de l'étape A, le mesure, le corrige, le mesure à nouveau et le coche ici avec les chiffres.

## La règle : plus de nouvelles fonctionnalités pendant l'étape A

VYRON a 380 commandes. Il n'en manque pas, mais il manque la preuve que chacune tient sur un vrai projet, un gros fichier ou un serveur qui plante. Pendant l'étape A, on n'ajoute ni commande ni panneau ni outil. On rend fiable, rapide et cohérent ce qui existe. Seule exception : une fonctionnalité demandée explicitement par le propriétaire du projet.

## La thèse du produit

Les éditeurs du marché se ressemblent : un éditeur, un terminal, un chat d'IA. VYRON a déjà ce qu'aucun n'a d'origine : Code Timeline, Hotspots, Knowledge Map, Project Memory, Dependency Guardian, Test Radar, Project Graph et un scanner de sécurité défensif.

**VYRON est l'IDE qui comprend votre projet dans la durée** : son historique, sa santé, qui connaît quoi, ses risques. Son IA s'appuie sur cette connaissance au lieu de seulement lire le fichier ouvert. Tout fonctionne en local d'abord ; le cloud est un choix, jamais une obligation.

Aujourd'hui, ces outils existent mais ne se parlent pas. Seule Project Memory nourrit l'IA. Les relier est le cœur de l'étape B.

## Chiffres clés

| Mesure | Valeur |
|---|---|
| Commits | 391 |
| Crates | 18 |
| Lignes de Rust (code, hors tests) | 160 200 |
| `vyron-ui` (interface) | 86 600 lignes hors tests, 54 % du code |
| `vyron-editor` (moteur d'édition) | 5 400 lignes hors tests |
| Plus gros fichiers | `i18n.rs` 16 000 lignes, `tests/workbench.rs` 11 900, `view.rs` 7 300, `buffer.rs` 5 500 |
| Commandes | 380, dont 182 avec un raccourci par défaut |
| Entrées de menu | environ 250 ; *Transformer* en a 54, *Outils › IA* 53 |
| Tests | 631, tous verts ; 19 tests marqués `#[ignore]` (vrais serveurs de langage et débogueurs) |
| `unwrap()` / `expect()` hors tests | 16 et 96, dont 74 dans `vyron-insight` |
| Code `unsafe` | interdit dans tout l'espace de travail (`unsafe_code = "forbid"`) |

## Mesures dans la vraie application

Version optimisée (`--release`), Linux, Xvfb sans carte graphique : le rendu passe par un rastériseur logiciel dans le processus. Les temps de processeur sont donc gonflés par le dessin. Ils servent à comparer avant et après, pas à promettre des chiffres absolus.

| Scénario | Résultat |
|---|---|
| Démarrage, fenêtre vide | fenêtre en 0,5 s ; 173 Mo de mémoire ; 0 % de processeur au repos |
| Petit fichier Rust du dépôt VYRON | **230 % de processeur pendant 25 s** après l'ouverture, puis retour à 0 % |
| Fichier de 5 Mo | 235 Mo à l'ouverture ; 288 Mo après 100 caractères tapés |
| Fichier de 50 Mo | 444 Mo (8,5 fois la taille du fichier) ; **96 % de processeur pendant au moins 5 s après la frappe** |
| Frappe (100 caractères) | 40 à 55 ms de processeur par touche, à peu près la même pour 1 Ko ou 50 Mo : le moteur ne travaille que sur la partie visible |
| **Fichier minifié : une ligne de 2,7 Mo** | **VYRON plante à l'ouverture.** egui demande au GPU un tampon de 430 Mo, au-delà de la limite de 256 Mo, et wgpu arrête le programme |
| Dépôt de 50 000 fichiers | fenêtre en 0,5 s ; liste des fichiers prête en moins de 5 s ; 169 Mo ; 0 % au repos |
| Aller au fichier (`Ctrl+P`) dans ce dépôt | « f1.rs » ne propose que 2 résultats sur les 500 fichiers de ce nom. Pour une requête sans résultat, le panneau dit « No command matches » au lieu de parler de fichiers |

Depuis A-12, le script est dans le dépôt : `scripts/mesures.sh chemin/vers/vyron` produit les fichiers de test, lance chaque scénario avec des dossiers de configuration neufs et le compteur d'images, puis écrit le tableau ci-dessous. Il demande Linux, X11 (il lance Xvfb s'il n'y a pas d'écran), `xdotool` et `awk`.

Tableau refait le 14/12/2026 avec ce script, après A-12. Les fichiers : `petit.rs` (1 Ko), `f5.rs` (5 Mo), `f50.rs` (50 Mo), `minifie.min.js` (une ligne de 2,7 Mo), `ligne50.json` (une ligne de 58 millions de caractères), `depot/` (50 000 fichiers). Pendant la frappe : 100 caractères en 3 s environ, puis le temps des images lu dans le journal (`layout.frame_times`). Les serveurs de langage ne sont pas lancés.

| Scénario | Fenêtre (ms) | Processeur, 15 premières s (s) | Mémoire à 15 s (Mo) | Repos (%) | Par touche (ms) | Images pendant la frappe | p50 (ms) | p95 (ms) | 5 s après la frappe (%) | Mémoire après (Mo) |
|---|---|---|---|---|---|---|---|---|---|---|
| vide | 507 | 0,8 | 170 | 0,0 | — | — | — | — | — | 170 |
| petit | 511 | 1,5 | 171 | 0,0 | 69,1 | 243 | 2,4 | 2,9 | 11,2 | 171 |
| f5 | 514 | 1,7 | 199 | 0,0 | 67,7 | 342 | 2,5 | 8,8 | 90,0 | 207 |
| f50 | 507 | 2,2 | 237 | 0,0 | 62,4 | 305 | 2,4 | 4,0 | 72,6 | 239 |
| minifie | 506 | 1,1 | 176 | 1,2 | 63,5 | 228 | 2,2 | 7,8 | 11,0 | 181 |
| ligne50 | 507 | 1,8 | 248 | 1,4 | 28,0 | 67 | 2,2 | 63,5 | 11,4 | 250 |
| depot | 507 | 0,8 | 172 | 0,0 | — | — | — | — | — | 172 |

Reste à comprendre : les fichiers de 5 et 50 Mo occupent encore 70 à 90 % du processeur dans les 5 s qui suivent la frappe, contre 11 % pour un petit fichier. Les échantillons montrent un fil de travail occupé en tâche de fond, pas le fil de l'interface (qui garde des images de 2,5 ms) : à chercher avec A-13, qui traque déjà une charge de fond à l'ouverture.

## Constats par chantier

### 1. Moteur et fiabilité

- **Un fichier à très longue ligne fait planter l'application** (mesuré ci-dessus). Les fichiers minifiés (`.min.js`, JSON d'une ligne, journaux) sont courants : c'est le défaut le plus grave trouvé.
- **Aucun gestionnaire de plantage.** Pas de `panic::set_hook` : un plantage ferme la fenêtre sans message, sans rapport, sans proposition de récupération au lancement suivant.
- **Un plantage perd le travail non enregistré.** Les documents modifiés ne sont mis de côté qu'à la fermeture normale de la fenêtre (`keep_unsaved`, `hot_exit.rs:96`, appelé seulement en quittant), jamais pendant le travail.
- **Serveurs de langage (LSP)** :
  - **le document entier est envoyé à chaque frappe** (`textDocument/didChange` complet, `ui/lsp.rs:834`). Le texte est copié et sérialisé dans le fil de l'interface, puis passe par un canal sans limite (`vyron-lsp/src/lib.rs:157`) : si le serveur ne lit plus, la mémoire grossit d'une copie du fichier par touche ;
  - un en-tête `Content-Length` aberrant est cru : `vec![0; length]` (`vyron-lsp/src/lib.rs:84`) peut faire tomber VYRON ;
  - un JSON invalide est ignoré en silence ; si c'était une réponse, la requête attend pour toujours ;
  - aucun délai d'expiration sauf au formatage (2 s) et au renommage de fichier (4 s) : un `initialize` bloqué laisse le serveur « en démarrage » indéfiniment ;
  - après un plantage du serveur : pas de redémarrage automatique, et ses diagnostics restent affichés ;
  - les modifications d'espace de travail (renommer, actions de code) ignorent les versions des documents, et les fichiers non ouverts sont écrits directement sur le disque.
- **Débogueur (DAP)** : mêmes faiblesses de lecture que le LSP. Pas de délai d'expiration. Une réponse `stackTrace` tardive réaffiche la ligne d'arrêt alors que le programme a repris. La compilation avant débogage ne peut pas être annulée. Pause envoie `threadId: 0`. Les requêtes inverses (`runInTerminal`, `startDebugging`) sont toutes refusées.
- **Terminal** : un programme peut écrire dans le presse-papiers sans rien demander (séquence OSC 52, `ui/terminal.rs:605`). Les commandes envoyées à un onglet terminé sont rejouées dans le shell suivant. La recherche relance une expression régulière sur 10 000 lignes à chaque image.
- **Extensions WebAssembly** (bien isolées : Wasmtime, carburant, 64 Mio, lecture limitée au projet, empreinte SHA-256 vérifiée) :
  - le temps passé dans les appels à l'hôte n'est pas borné (pas d'interruption par époque) ;
  - la croissance des tables n'est pas limitée ;
  - la compilation Cranelift se fait dans le fil de l'interface ;
  - l'ABI n'est pas versionnée dans le module ;
  - les journaux d'une extension ne sont jamais montrés à l'utilisateur.
- **`vyron-insight`** concentre 74 des 112 `unwrap`/`expect` hors tests (`test_radar.rs`, `seclab.rs`, `colors.rs`, `graph.rs`…). Chacun est un plantage possible sur une entrée inattendue.

### 2. Expérience et fluidité

Plusieurs opérations tournent dans le fil de l'interface et la figent sur un gros projet. Les plus graves :

| Où | Quand | Effet |
|---|---|---|
| Fenêtre des différences Git (`git.rs:1534`) | à chaque image | copie du document (ou lecture du disque), puis diff complet |
| Code Timeline (`timeline.rs:268`) | à chaque image | copie du document ou lecture du disque |
| Database Studio (`vyron-db/src/lib.rs:1278`) | à l'ouverture | parcourt le projet sur 4 niveaux sans `.gitignore` ni limite, et ouvre chaque fichier |
| Recherche dans le fichier (`find.rs:121`) | à chaque modification | copie tout le document en `Vec<char>`, soit environ 200 Mo pour 50 Mo |
| Complétion par mots (`lsp.rs:1853`) | à chaque mot tapé sans LSP | copie et découpe le document et jusqu'à 20 autres |
| Explorateur : copier, dupliquer, corbeille, renommer (`files.rs`) | à l'action | copie récursive et réécriture des liens Markdown sans fil séparé |
| Panneau Git (`git.rs:1111`) | à chaque image | clone tout le statut et dessine toutes les lignes, sans virtualisation |
| Espaces de travail parallèles (`workspaces.rs`) | à l'action | `git worktree add` (extraction complète) dans le fil de l'interface |
| Marges Git (`git.rs:209`) | à chaque frappe | copie du document et diff complet |
| Retour à la ligne (`wrap.rs:94`) | à chaque frappe et à chaque pixel de redimensionnement | recalcule l'index de tout le document |
| Coloration (`editor.rs:723`) | après formatage, remplacement global, rechargement | recolore depuis la ligne 1 jusqu'à l'écran |

Sont déjà bien faits en tâche de fond : lecture et écriture des fichiers, recherche dans le projet, état Git périodique et actions Git, tous les scanners (Hotspots, Knowledge Map, sécurité…), le réseau, Database Studio une fois connecté, les serveurs de langage et le terminal.

Autres constats :
- **380 commandes et des menus surchargés.** *Transformer* compte 54 entrées et *Outils › IA* 53. Ajouter une entrée au menu *Édition* le fait déborder dans la fenêtre de test de 800 px.
- **Des outils très éloignés du métier d'éditeur** vivent dans le cœur : Game Studio, Model Studio, Security Lab, Security Toolkit, Color Studio. Ils alourdissent l'interface de tout le monde.
- **La documentation d'accueil est illisible.** Dans `README.fr.md`, « ce qui fonctionne aujourd'hui » tient en un seul paragraphe de plusieurs milliers de caractères.

### 3. IA

| Sujet | Aujourd'hui |
|---|---|
| Fournisseurs | Nombreux (Ollama, LM Studio, OpenRouter, Mistral, Groq, Anthropic, OpenAI…), trois protocoles |
| Ce que voit le chat | Le fichier ouvert autour du curseur, et ce qu'on mentionne avec `@` (fichier, sélection, problèmes, diff, terminal) |
| Ce que voit l'agent | Une liste du dossier racine, puis ses outils : lister, lire, rechercher par texte, écrire, supprimer, exécuter. **Ni index, ni symboles, ni LSP** |
| Modifications sur plusieurs fichiers | Écrites tout de suite sur le disque ; on garde ou annule chaque fichier **après coup** |
| Mémoire et règles | Project Memory et les fichiers de règles (`AGENTS.md`, `VYRON.md`…) sont envoyés en entier, dans une limite de taille, sans tri par pertinence |
| Commandes | L'agent demande à chaque exécution (une fois, toujours, refuser) ; arrêt au bout de 120 s |
| Comparer des modèles | Absent |
| Clés d'API | En clair dans `keys.toml` (droits 0600 sous Unix), pas dans le trousseau du système |
| Outils du projet utilisés par l'IA | Project Memory seulement. Hotspots, Knowledge Map, Graph, Test Radar, Dependency Guardian, Code Radar et Timeline ne lui servent pas |

### 4. Écosystème

- L'API des extensions n'est pas versionnée ni stabilisée. Seules deux fonctions de l'hôte sont offertes (`log`, `read_file`). Il n'y a pas de catalogue en ligne et seulement trois extensions d'exemple (`case`, `encode`, `stats`).
- Import de configuration : thèmes et réglages « façon » d'autres éditeurs existent déjà. Il manque un import des raccourcis et des réglages d'un projet existant en un clic.

### 5. Distribution publique

- La CI produit 5 archives zip (Windows x86_64, macOS arm64 et x86_64, Linux x86_64 et arm64) qui contiennent l'exécutable nu et les licences.
- Il manque : installateurs (`.msi`, `.dmg` avec un `.app`, `.deb`/`.rpm`/AppImage), signature et notarisation, mises à jour automatiques, releases GitHub numérotées avec changelog, un formulaire de rapport de bug qui joint la version et le journal. La version est restée `0.1.0`.

## Étape A : stabiliser

Décision du propriétaire (13/12/2026) : toute la feuille de route est à faire, dans l'ordre A, puis B, puis C, **sauf A-18 et C-02**.

Ordre de travail : P0 (plantages, pertes de données, gels), puis P1 (performance et cohérence), puis P2 (architecture). Un point est coché quand sa condition « fait quand » est vérifiée, avec les mesures avant et après notées ici.

### P0 : plantages, pertes de données, gels

- [x] **A-01 · Les lignes très longues ne font plus planter VYRON.** *Fait le 13/12/2026 : une ligne est mise en forme par morceaux de 1 024 colonnes, et seuls les morceaux proches de la vue sont mis en forme et dessinés. Au-delà de 64 Ko, une ligne passe en mode « ligne longue » : sans coloration, une tabulation y vaut une espace, et seule la partie visible est traitée. Tests : `a_very_long_line_is_drawn_without_flooding_the_graphics_card` (banc de l'interface) et `a_long_line_is_laid_out_in_pieces_and_only_near_the_view` (unitaire).* Couper le dessin d'une ligne à ce qui est visible, ou au-delà d'une longueur passer en mode « ligne longue » (sans coloration ni mise en forme coûteuse). *Fait quand* : `long.js` (une ligne de 2,7 Mo) et une ligne de 50 Mo s'ouvrent, défilent et s'éditent ; un test de non-régression couvre le cas.
- [x] **A-02 · Un plantage laisse une trace et rien ne se perd.** *Fait le 13/12/2026 : à chaque panique, un rapport `crash-<horodatage>.txt` est écrit dans le dossier des journaux (version, système, fil d'exécution, message, endroit du code, pile d'appels ; les dix derniers sont gardés). Deux secondes après une modification, les documents non enregistrés sont mis de côté en arrière-plan, et le fichier est retiré quand il n'y a plus rien à garder. Au lancement suivant, le rapport s'ouvre avec un message, et les documents reviennent, toujours non enregistrés. Tests : `a_panic_writes_a_report` (vrai crochet de panique, dans un binaire à part) et `unsaved_work_comes_back_after_a_crash` (banc de l'interface).* Gestionnaire de panique qui écrit un rapport local (version, système, pile d'appels, sans contenu de fichier). Les documents non enregistrés sont aussi mis de côté pendant le travail (quelques secondes après une modification), pas seulement en quittant. Au lancement suivant : un message, le rapport à copier, et les documents récupérés. *Fait quand* : une panique provoquée en test produit le rapport, et un document modifié puis « planté » revient au lancement suivant.
- [x] **A-03 · Le client LSP résiste à un serveur défaillant.** *Fait le 13/12/2026 : un en-tête est borné (4 Ko par ligne, 32 lignes), un message de plus de 128 Mo est sauté sans être gardé, une longueur de plus d'un gigaoctet arrête le serveur. Une réponse qui n'est pas du JSON répond quand même à sa requête (par une erreur). Chaque requête a un délai (30 s, 60 s pour `initialize`) ; une réponse en retard est ignorée ; à l'arrêt du serveur, chaque requête en attente reçoit une erreur. Un serveur qui s'arrête, ou qui ne répond pas à `initialize`, voit ses problèmes effacés et redémarre, trois fois au plus en cinq minutes, avec un message. Tests : `failing_server` (7 scénarios d'un faux serveur, dans `vyron-lsp`), `fake_language_server` (parcours complet dans l'interface) et `broken_frames_are_bounded`.* `Content-Length` borné. Un JSON invalide ne laisse pas de requête en attente. Délais d'expiration sur toutes les requêtes (`initialize` compris). Au plantage : diagnostics effacés, un redémarrage automatique (pas plus de 3 en 5 minutes), un message clair. *Fait quand* : un faux serveur de test qui envoie du JSON invalide, un en-tête énorme, puis se bloque et plante, ne fige ni ne fait tomber VYRON.
- [x] **A-04 · Le LSP ne reçoit plus le fichier entier à chaque frappe.** *Fait le 13/12/2026 : à un serveur qui les accepte, seule la plage modifiée part, calculée en comparant le texte envoyé au texte actuel (les morceaux partagés sont sautés, le coût ne dépend pas de la taille du fichier). À un serveur qui veut le texte entier, les frappes partent ensemble, au plus toutes les 75 ms. Le texte est copié et mis en JSON sur le fil d'écriture ; au-delà de 64 messages en attente, les changements patientent et partent ensemble. Avant chaque requête, les changements en attente partent. Tests : `only_the_range_changed_is_sent_and_the_copy_of_the_server_is_the_text` et `whole_texts_go_together_while_typing` (faux serveur qui garde sa copie du document), `how_a_server_hears_of_changes`.* Synchronisation incrémentale quand le serveur l'accepte, sinon regroupement des frappes (50 à 100 ms). Copie et sérialisation hors du fil de l'interface, file d'envoi bornée. *Fait quand* : sur le fichier de 5 Mo, le coût par touche ne dépend plus de la taille du fichier, mesuré avant et après.
- [x] **A-05 · Le débogueur résiste aussi.** *Fait le 13/12/2026 : chaque requête au débogueur a un délai (30 s, 60 s pour démarrer) ; sans réponse, la console le dit, la session s'arrête si c'est `initialize`, `launch` ou `configurationDone`, et continue sinon ; une réponse arrivée trop tard est ignorée. Ce qui dépend d'un arrêt (pile, portées, variables) porte une époque : la réponse d'un arrêt plus ancien, ou d'un autre cadre, est ignorée. La compilation (Cargo, compilateur C) tourne dans un groupe de processus à elle et s'arrête avec la session, avec ce qu'elle a lancé. Pause envoie le fil du dernier arrêt, ou demande les fils au débogueur. Au passage, `kill -KILL -<groupe>` ne faisait rien avec le `kill` de procps : la forme POSIX `kill -s KILL -- -<groupe>` est utilisée, aussi par Code Playground et Test Radar. Tests : `a_silent_debugger_runs_out_of_time`, `every_request_runs_out_of_time_on_its_own`, `a_late_answer_is_dropped` (faux débogueur), `a_debugger_that_never_launches_is_left`, `a_call_stack_that_never_comes_does_not_stop_the_session`, `the_call_stack_of_an_older_stop_is_dropped`, `pause_names_a_thread_of_the_program` (interface et faux débogueur), `a_build_stops_when_the_session_stops`, `what_a_program_started_stops_with_it`.* Délais d'expiration, réponses `stackTrace` périmées ignorées, compilation annulable, `threadId` réel pour Pause. *Fait quand* : tests de non-régression pour chaque cas.
- [x] **A-06 · Plus de travail lourd à chaque image.** *Fait le 14/12/2026 : la fenêtre des différences garde son résultat et ne le recalcule que si le texte (version du document, ou date et taille du fichier), le fichier ou le commit changent ; Code Timeline compte les lignes de chaque version une fois, à la lecture de l'historique, et ne relit le texte actuel que pour comparer ou quand il a changé ; le guide d'indentation actif est gardé tant que la version, la ligne du curseur et la tabulation ne bougent pas (il copiait jusqu'à 4 000 lignes à chaque image) ; la visionneuse d'images ne relit le dossier que si sa date change ; le statut Git est partagé au lieu d'être copié. Mesure (fichier de 5 Mo, fil principal, sous Xvfb) : au repos, le fil principal reste sous 1 % — ce qui reste vient du clignotement du curseur et du rendu logiciel de Xvfb, pas de VYRON. Tests : `the_differences_are_found_again_only_when_the_text_changes`, `a_picture_is_read_with_its_pixels` (voisins lus une fois).* Fenêtre des différences, Code Timeline, voisins de la visionneuse d'images, statut du panneau Git : un résultat en cache, recalculé seulement quand la version du document ou le statut change. *Fait quand* : le processeur au repos, fenêtre ouverte sur le fichier de 5 Mo, descend près de 0 %.
- [x] **A-07 · Les actions longues ne figent plus l'interface.** Database Studio (recherche des bases dans une tâche de fond, avec `.gitignore` et une limite), opérations de fichiers de l'explorateur, création et suppression d'espaces de travail Git, mise à jour des liens Markdown après un renommage. *Fait quand* : chacune affiche une progression et l'interface reste fluide sur le dépôt de 50 000 fichiers.
  - [x] *Étape 1 (14/12/2026) — Database Studio.* La recherche des bases tourne sur un fil à elle : la fenêtre s'ouvre tout de suite et compte les fichiers examinés ; elle laisse de côté les dossiers que Git ignore en tant que dossiers (`out/`, `node_modules/`…), mais pas un dossier dont il ignore chaque fichier (`*.db` : les bases de développement le sont souvent) ; elle va du plus proche de la racine au plus profond, s'arrête après 20 000 fichiers et le dit ; elle s'arrête aussi quand on change de dossier. Tests : `the_search_leaves_out_what_it_is_told_and_stops_at_its_limit`, `lists_the_folders_git_ignores_whole`, `the_databases_come_when_the_search_is_over`, `database_studio_looks_for_the_databases_without_waiting`.
  - [x] *Étape 2 (14/12/2026) — opérations de fichiers de l'explorateur.* Copier-coller, dupliquer et mettre à la corbeille tournent sur un fil à eux : l'explorateur affiche « Copie de « out » : 7 046 fichiers » avec un bouton Annuler, ou « Mise à la corbeille de… » ; une copie annulée ou ratée ne laisse rien à moitié copié et le dit. Couper-coller et renommer restent des renommages, instantanés. Tests : `a_copy_counts_its_files_and_a_stopped_copy_leaves_nothing`, `a_copy_runs_beside_the_interface_and_can_be_stopped` ; les tests de l'explorateur existants passent par la tâche de fond.
  - [x] *Étape 3 (14/12/2026) — espaces de travail Git.* Parallel Workspaces fait créer et supprimer l'espace par Git sur un fil à lui : un bandeau dit « Création de l'espace de travail « essai »… 2 s » ou « Suppression de … », les autres actions de la fenêtre attendent la fin (Git tient le dépôt), et une erreur de Git s'affiche dans la fenêtre. Le chemin proposé n'est plus recalculé pendant la création (il devenait « repo-essai-2 »). Tests : `git_makes_and_removes_a_workspace_beside_the_interface` ; `parallel_workspaces_keep_the_tabs_of_each_branch` attend maintenant la fin de la suppression.
  - [x] *Étape 4 (14/12/2026) — liens Markdown après un renommage.* Les documents ouverts suivent tout de suite ; les fichiers sur le disque sont mis à jour sur un fil à lui, qui parcourt maintenant tout le projet (avant, il s'arrêtait aux 4 000 premiers fichiers et oubliait les autres liens) en laissant de côté les dossiers cachés, `target`, `node_modules` et ceux que Git ignore en entier ; l'explorateur affiche « Mise à jour des liens Markdown : N fichiers examinés ». Reste hors de ce point : la recherche des utilisations d'un titre et le renommage d'un titre gardent leur limite de 4 000 fichiers. Test : `every_markdown_file_of_a_large_project_follows_a_rename` ; `markdown_links_follow_a_file_renamed_in_the_explorer` passe par la tâche de fond.
- [x] **A-08 · Le terminal demande avant d'écrire dans le presse-papiers.** OSC 52 : réglage « demander », « toujours », « jamais », « demander » par défaut. Les commandes envoyées à un onglet terminé ne sont plus rejouées. *Fait quand* : tests de non-régression.
- [x] **A-09 · Les extensions sont bornées dans le temps.** Interruption par époque (temps réel), limite des tables, compilation hors du fil de l'interface, journaux visibles dans un panneau. *Fait quand* : une extension qui boucle sur `read_file` est arrêtée au bout du délai, test à l'appui.
  - [x] *Étape 1 (14/12/2026) — temps réel et tables.* Chaque commande a 3 s (`TIME`), quoi qu'elle fasse : son propre travail ou ce qu'elle demande à VYRON (lire des fichiers), que le carburant ne compte pas. Une horloge fait passer les époques du moteur toutes les 50 ms pendant la commande ; chaque commande regarde sa propre échéance, si bien que plusieurs commandes à la fois ne se gênent pas. Les tables ne dépassent plus 10 000 éléments (`TABLE_ELEMENTS`) : elles grandissaient hors des 64 Mio comptés. Tests : `a_module_that_reads_files_without_end_is_stopped_on_time`, `a_module_may_not_grow_a_table_without_end`.
  - [x] *Étape 2 (14/12/2026) — compilation hors du fil de l'interface.* Les modules du catalogue (au premier affichage de la vue Extensions) et celui d'une extension installée depuis un dossier sont compilés sur un fil à part ; la vue affiche « Vérification du catalogue… » ou « Vérification de l'extension… » en attendant, puis la question des permissions. L'exécution compilait déjà sur un fil à part. Test : `extensions_install_with_their_permissions_and_run_from_the_palette` vérifie que la première image et la commande d'installation ne font que lancer la compilation.
  - [x] *Étape 3 (14/12/2026) — journaux visibles.* Ce qu'une extension écrit avec `log` est gardé quoi qu'il advienne de la commande (`run_logged`), y compris quand elle échoue ou est arrêtée, ce qui est justement le moment où il sert. Les 200 dernières lignes de chaque extension s'affichent dans sa fiche de la vue Extensions (« Journal · N lignes », repliable, avec « Effacer le journal ») et dans le panneau Sortie. Tests : `what_a_module_logged_is_kept_when_it_fails`, `what_an_extension_logs_shows_in_its_card_even_when_it_fails`.

### P1 : performance et cohérence

- [x] **A-10 · Mémoire des gros fichiers.** 444 Mo pour 50 Mo aujourd'hui. Trouver d'où viennent les copies (recherche, marges Git, complétion par mots, retour à la ligne) et viser moins de 3 fois la taille du fichier. *Mesure* : `rss` du scénario 50 Mo. *Fait le 14/12/2026 : sur un gros fichier, le serveur de langage n'est interrogé (couleurs des noms, indications) que sur les lignes affichées et 300 autour ; ses réponses ne sont plus recopiées ; les messages qui portent tout le texte sont écrits au fil de l'eau ; plus de copie du texte pour les marges Git hors dépôt, ni en caractères de 4 octets pour la recherche ; la complétion par mots lit 1 million de caractères autour du curseur ; la sauvegarde de secours écrit le texte directement ; les copies du texte sont faites à leur taille d'un coup. Il reste de la mémoire gardée par l'allocateur après les gros travaux d'arrière-plan : la mesure varie de 242 à 311 Mo d'un essai à l'autre (voir A-11).*
- [x] **A-11 · Plus de travail après chaque frappe sur les gros fichiers.** *Constat du 13/12/2026 : sur une ligne unique de 50 Mo, chaque touche coûte encore environ 1,5 s de processeur (copie de la ligne et travaux après modification). Et sur le fichier de 5 Mo, même sans le coût du LSP (A-04), l'interface ne fait que 8 images pendant 100 touches tapées en 3 s : un autre travail à chaque image dépend de la taille du fichier.* Marges Git, index du retour à la ligne, JSON, conflits, comparaison : regroupés après la frappe, en tâche de fond, ou limités à la zone modifiée. *Mesure* : le processeur après la frappe sur 50 Mo, 96 % aujourd'hui. *Étape 1 faite le 14/12/2026 : les lignes collantes du haut de l'éditeur cherchaient la tête de leur bloc en remontant ligne par ligne, avec une copie de chaque ligne, après chaque frappe (926 000 lignes dans le bloc de `main` du fichier de 50 Mo) ; elles lisent maintenant le texte à reculons, morceau par morceau, et gardent leur résultat tant que la ligne et celles du dessus ne changent pas. Une carte de survol sans contenu (le serveur n'a rien à dire du mot sous le pointeur) se refermait et se rouvrait toutes les demi-secondes, en redemandant au serveur : le mot est maintenant retenu. Tests : `the_blocks_are_looked_for_again_only_when_the_lines_they_read_change`, `a_line_above_is_found_reading_backwards_as_line_by_line`, `the_pieces_before_a_position_read_backwards_are_the_text_before_it`, `a_word_with_nothing_to_say_is_asked_about_once_while_the_pointer_rests`. Étape 2 faite le 14/12/2026 : sur une ligne de plus de 64 000 caractères, l'éditeur ne lit plus que la partie affichée et 1 024 caractères de chaque côté, pour la dessiner, placer un clic, les guides, les occurrences du mot et la minimap ; la ligne n'est plus copiée en entier, ni pour la coloration ni pour retrouver l'état du coloriage des lignes suivantes. Tests : `on_a_very_long_line_a_click_lands_in_the_part_in_view`, `a_long_line_is_laid_out_around_the_view`, `a_long_line_is_neither_copied_nor_coloured`. Le décompte des images du fichier de 5 Mo pendant la frappe passe à A-12, qui apporte le compteur.*
- [x] **A-12 · Des mesures reproductibles dans le dépôt.** Un script `scripts/mesures.sh` qui produit les fichiers de test et lance les scénarios de ce document, plus un compteur de temps par image (p50, p95) activable par un réglage. *Fait quand* : le tableau des mesures se refait d'une commande. Avec ce compteur, compter aussi les images du fichier de 5 Mo pendant la frappe (reste d'A-11). *Fait le 14/12/2026 : `scripts/mesures.sh` refait le tableau de « Mesures dans la vraie application » d'une commande ; le réglage `layout.frame_times` affiche dans la barre d'état les images par seconde, p50 et p95 de la dernière seconde, et les écrit dans le journal. Le compteur a montré trois choses, corrigées ici : l'indicateur d'attente (« le serveur réfléchit ») redessinait toute la fenêtre à chaque image, il se contente de 20 images par seconde ; une modification faite ailleurs que tout en haut faisait recolorier le fichier depuis la première ligne, et un saut à la fin d'un fichier de 50 Mo coloriait toutes les lignes du dessus (images de 1,4 s) : la coloration repart de la ligne modifiée, et une ligne lointaine part de 2 000 lignes plus haut ; sur une ligne de 58 millions de caractères, la complétion des chemins et la détection du JSON tassé copiaient toute la ligne ou tout le texte à chaque touche. Fichier de 5 Mo pendant la frappe : 342 images au lieu de 8 dans le constat. Tests : `the_time_of_the_frames_is_shown_once_asked_for`, `a_spinner_asks_for_twenty_frames_a_second_not_for_every_frame`, `a_change_made_elsewhere_colours_again_from_its_line_not_from_the_top`, `a_line_far_below_is_read_from_a_little_above_it_not_from_the_top`, `only_the_end_of_a_very_long_line_is_read_before_the_caret`, `crammed_json_is_seen_in_the_rope_as_in_the_text`, et deux tests du calcul des centiles.*
- [ ] **A-13 · Le démarrage sur un vrai projet.** Trouver ce qui occupe 230 % du processeur pendant 25 s à l'ouverture d'un fichier du dépôt VYRON, et le rendre paresseux ou moins prioritaire. *Mesure* : processeur et temps jusqu'au repos. *Étape 1 faite le 14/12/2026 : les 230 % viennent surtout de rust-analyzer et du `cargo check` qu'il lance (100 à 350 % à eux seuls), et VYRON y ajoutait 104 à 134 % : chaque message du serveur, dont ses centaines d'annonces d'avancement, redessinait la fenêtre (34 à 44 images par seconde). Un message que le serveur envoie de lui-même attend maintenant au plus 100 ms, et ceux de cet intervalle font une seule image ; les réponses restent immédiates. Les serveurs de langage sont lancés à une priorité plus basse que la fenêtre (`nice` 10 sous Linux et macOS, « en dessous de la normale » sous Windows), et les programmes qu'ils lancent en héritent. Tests : `notifications_wake_the_window_a_little_later_answers_at_once`, `a_server_runs_below_the_priority_of_the_window`. Reste (étape 2) : le fil de fond qui travaille encore 5 s après la frappe sur les fichiers de 5 et 50 Mo (vu avec A-12).*
- [ ] **A-14 · « Aller au fichier » fiable sur un gros dépôt.** Tous les fichiers correspondants sont trouvés (500 `f1.rs` sur 500), le texte « aucun fichier » remplace « No command matches » en mode fichiers, et le classement reste instantané. *Fait quand* : test sur 50 000 fichiers.
- [ ] **A-15 · Panneaux et explorateur virtualisés.** Explorateur, panneau Git, Markdown : ne construire que les lignes visibles. *Mesure* : temps par image avec 5 000 fichiers modifiés et un dossier de 10 000 fichiers ouvert.
- [ ] **A-16 · Les vrais serveurs dans la CI.** Les 19 tests ignorés (rust-analyzer, pyright, clangd, lldb-dap, gdb) tournent dans la CI, comme Neovim et les bases de données. *Fait quand* : `cargo test -- --ignored` passe dans la CI.
- [ ] **A-17 · Parcours de bout en bout.** Scénarios complets dans le banc de test de l'interface : ouvrir un projet, rechercher, renommer un symbole, déboguer jusqu'à un point d'arrêt, faire un commit, rouvrir la session. *Fait quand* : 5 parcours verts dans la CI.
- [x] ~~**A-18 · Menus et commandes remis à plat.**~~ *Écarté par le propriétaire le 13/12/2026 : ne pas traiter.*
- [ ] **A-19 · Les `unwrap`/`expect` de production revus.** D'abord les 74 de `vyron-insight`. Chacun devient une erreur gérée, ou un invariant documenté et testé.

### P2 : architecture

- [ ] **A-20 · Découper `vyron-ui`.** Sortir d'abord les outils autonomes dans leurs propres crates (Security Toolkit, Game Studio, Model Studio, Database Studio côté interface), derrière une interface commune de panneau. Puis séparer le plan de travail (`workbench`), la vue de l'éditeur et les panneaux. *Mesure* : lignes de `vyron-ui`, temps de compilation incrémentale après une modification de `view.rs`.
- [ ] **A-21 · Traductions hors du code.** Les 16 000 lignes de `i18n.rs` passent dans un fichier par langue, chargé et vérifié à la compilation : une clé manquante reste une erreur.
- [ ] **A-22 · Tests de l'interface rangés par domaine.** `tests/workbench.rs` (11 900 lignes) découpé par domaine : édition, onglets, Git, Markdown, IA…

## Étape B : se distinguer

Quand l'étape A est terminée (hors A-18). Ordre : B-01 à B-08.

- **B-01 · Une IA qui connaît le projet.** Index local des symboles (via les serveurs de langage) et recherche sémantique optionnelle. Outils de l'agent : définition, références, symboles.
- **B-02 · Les outils du projet au service de l'IA.** Mentions et outils `@hotspots`, `@experts`, `@graphe`, `@tests`, `@dependances`, `@historique`. Exemple : « ce fichier est un point chaud, seule Nora Petit le connaît, ses tests sont instables : propose un changement prudent ».
- **B-03 · Modifier plusieurs fichiers avec validation avant écriture.** L'agent propose un ensemble de diffs ; vous acceptez ou refusez chaque morceau avant que le disque change. Annulation globale d'un clic.
- **B-04 · Mémoire du projet choisie par pertinence.** Les notes liées aux fichiers en cours passent en premier ; plus d'envoi en bloc.
- **B-05 · Corriger avec preuve.** L'agent lance les tests concernés, lit Test Radar (tests instables, lents) et montre avant et après.
- **B-06 · Comparer des modèles.** Une même demande envoyée à plusieurs modèles, réponses côte à côte avec coût et temps.
- **B-07 · Un écran « Santé du projet ».** Points chauds, savoir orphelin, dépendances vulnérables, tests instables, secrets : une page d'accueil qui dit quoi faire en premier.
- **B-08 · Clés d'API dans le trousseau du système** (Keychain, Credential Manager, Secret Service).

## Étape C : distribuer

- **C-01 · Installateurs** : `.msi` (Windows), `.dmg` avec un `.app` (macOS), `.deb`, `.rpm` et AppImage (Linux).
- ~~**C-02 · Signature des exécutables** (Authenticode, Developer ID et notarisation).~~ *Écarté par le propriétaire le 13/12/2026 : ne pas traiter.*
- **C-03 · Mises à jour automatiques**, vérifiées par signature, avec un canal stable et un canal de préversions.
- **C-04 · Versions numérotées** (`0.x` puis `1.0`), releases GitHub et changelog produit à partir des commits.
- **C-05 · Signaler un bug depuis VYRON** : version, système et journal joints, sans contenu de fichier, avec l'accord de l'utilisateur.
- **C-06 · Documentation** : un guide court par tâche à la place des paragraphes-fleuves du README ; le README devient une page d'accueil.
- **C-07 · API d'extensions 1.0** : ABI versionnée, SDK documenté, catalogue en ligne, règles de compatibilité.

## Journal des mesures

Une ligne par point traité : date, point, mesure avant, mesure après, commit.

| Date | Point | Avant | Après | Commit |
|---|---|---|---|---|
| 13/12/2026 | Audit initial | voir « Mesures dans la vraie application » | — | — |
| 13/12/2026 | A-01, ligne de 2,7 Mo | plantage à l'ouverture (tampon GPU de 430 Mo, limite 256 Mo) | s'ouvre ; 0,27 Mo de triangles par image ; 183 Mo de mémoire (173 Mo à vide) ; 34 ms de processeur par touche | « Plus de plantage sur les lignes très longues » |
| 13/12/2026 | A-01, ligne de 50 Mo | 3,6 à 4,6 Go de mémoire, frappe sans effet visible (avec le découpage seul) | 242 Mo ; frappe et enregistrement corrects ; environ 1,5 s de processeur par touche (suite : A-11) | idem |
| 13/12/2026 | A-01, banc de test, ligne de 3 millions de caractères | 280 Mo de triangles par image | 0,27 Mo | idem |
| 13/12/2026 | A-02, vraie application : frappe, puis arrêt brutal (`kill -9`) 4 s après | texte perdu, aucune trace de l'arrêt | texte mis de côté 2 s après la frappe et revenu non enregistré au relancement ; fichier sur le disque intact ; rapport ouvert avec un message | « Un plantage laisse une trace et rien ne se perd » |
| 13/12/2026 | A-03, faux serveur : longueur annoncée de 100 Go | VYRON entier s'arrête (« memory allocation of 100000000000 bytes failed ») | le serveur est arrêté, la requête reçoit une erreur, VYRON continue (0,1 s) | « Le client LSP résiste à un serveur défaillant » |
| 13/12/2026 | A-03, faux serveur : JSON invalide, serveur muet, `initialize` sans réponse, plantage | la requête attend pour toujours (rien après 5 s) | une erreur pour chaque requête : tout de suite (JSON invalide, plantage) ou au bout du délai | idem |
| 13/12/2026 | A-03, vraie application : un serveur Rust qui plante à chaque frappe | serveur mort jusqu'au redémarrage à la main, ses problèmes restent affichés | problèmes effacés, 3 redémarrages puis abandon avec un message ; 4 démarrages en tout, aucun processus orphelin, édition intacte | idem |
| 13/12/2026 | A-04, fichier de 5 Mo, serveur par plages, 100 touches | 36,7 Mo envoyés (5,2 Mo par envoi) | 108 octets envoyés ; copie du serveur identique au fichier enregistré | « Le LSP ne reçoit plus le fichier entier à chaque frappe » |
| 13/12/2026 | A-04, fichier de 5 Mo, temps du fil de l'interface par envoi (mode optimisé) | 14 ms (copie et JSON du texte entier) | 5 µs (plage calculée sur les morceaux partagés) | idem |
| 13/12/2026 | A-04, fichier de 2 Mo, serveur au texte entier, 40 touches | un envoi du texte entier par touche | au plus un envoi toutes les 75 ms (test `whole_texts_go_together_while_typing`) | idem |
| 13/12/2026 | A-05, vraie application : Maj+F5 pendant la compilation d'un projet Cargo (script de compilation de 45 s) | `cargo build` tourne encore 3 s après l'arrêt, jusqu'au bout | `cargo build` et ce qu'il a lancé arrêtés tout de suite (0 processus 3 s après) | « Le débogueur résiste à un adaptateur défaillant » |
| 13/12/2026 | A-05, faux débogueur : `launch` ou `stackTrace` sans réponse | la session attend pour toujours | message au bout du délai ; session arrêtée (`launch`) ou qui continue (`stackTrace`) | idem |
| 13/12/2026 | A-05, faux débogueur : pile du 1er arrêt reçue après celle du 2e | l'éditeur revient à la ligne et aux variables du 1er arrêt | réponse ignorée, l'éditeur reste au 2e arrêt | idem |
| 13/12/2026 | A-05, Pause (F6) | `threadId: 0`, refusé par un débogueur strict (lldb-dap l'ignore) | fil du dernier arrêt, ou le premier des fils demandés au débogueur | idem |
| 14/12/2026 | A-06, fichier de 5 Mo, fenêtre des différences, souris qui bouge (fil principal) | 57 % | 9 % | « Plus de travail lourd à chaque image » |
| 14/12/2026 | A-06, Code Timeline ouverte, souris qui bouge (fil principal) | 35 % | 9 % | idem |
| 14/12/2026 | A-06, fichier seul, souris qui bouge (fil principal) | 18 % | 9 % | idem |
| 14/12/2026 | A-06, au repos, fenêtre des différences (fil principal) | 0,75 % | 0,9 % (clignotement du curseur ; tout le processus : 27 % → 22 %, surtout le rendu logiciel de Xvfb) | idem |
| 14/12/2026 | A-07 (étape 1), Database Studio ouvert sur un projet de 50 000 fichiers (30 000 dans `out/`, ignoré par Git), cache disque vidé | interface figée 2,0 s (1,8 s sur le dépôt de 50 000 fichiers sans dossier ignoré) ; à 0,3 s, la palette est encore affichée | fenêtre ouverte tout de suite, « 5 422 fichiers examinés » à 0,3 s ; fil de l'interface jamais en attente du disque (0 échantillon sur 60, contre 8) ; `out/` sauté, `data/app.db` (ignoré par `*.db`) trouvé | « Database Studio cherche les bases sans figer l'interface » |
| 14/12/2026 | A-07 (étape 2), « Dupliquer » sur un dossier de 30 000 fichiers (119 Mo), cache disque vidé | interface figée 2,3 s ; à 0,3 s, le menu est encore affiché ; fil de l'interface : 830 ms de calcul dans les 3 s ; impossible d'arrêter | à 0,3 s, « Copie de « out » : 7 046 fichiers » et Annuler ; fil de l'interface : 120 ms dans les 3 s ; Annuler à 0,4 s : rien ne reste, « Copie… annulée » | « L'explorateur copie et met à la corbeille sans figer l'interface » |
| 14/12/2026 | A-07 (étape 3), Parallel Workspaces sur le dépôt de 50 000 fichiers, cache disque vidé : créer l'espace « essai », puis le supprimer | création : fil de l'interface bloqué environ 1 s en attente de Git (21 échantillons sur 80), rien ne bouge à 0,3 s ; suppression : bloqué pendant toute la mesure (80 sur 80, 4 s), Git met environ 20 s | création : bandeau « Création… » à 0,3 s, fil de l'interface en attente de Git 1 fois sur 80 ; suppression : bandeau « Suppression… 4 s », 4 sur 80 ; même durée côté Git | « Parallel Workspaces crée et supprime sans figer l'interface » |
| 14/12/2026 | A-07 (étape 4), renommer `docs/guide.md` dans l'explorateur sur le dépôt de 50 000 fichiers, 800 fichiers Markdown y menant (300 dans `docs/`, 500 répartis dans `src/`), cache disque vidé | 336 fichiers sur 800 mis à jour (36 sur 500 dans `src/` : parcours arrêté à 4 000 fichiers) ; le parcours se fait sur le fil de l'interface (70 ms de calcul) | 800 sur 800 (« Markdown links updated: 1100 (files: 800) ») ; tout le projet parcouru sur un fil à lui ; fil de l'interface : 50 ms de calcul, jamais en attente du disque (0 sur 80) | « Les liens Markdown suivent un renommage dans tout le projet, en tâche de fond » |
| 14/12/2026 | A-08, un programme du terminal écrit « nora@example.com » dans le presse-papiers (OSC 52) ; une commande envoyée à un onglet dont le shell est terminé | presse-papiers remplacé sans rien afficher ; la commande attendait dans l'onglet terminé et était rejouée au redémarrage | presse-papiers inchangé, bandeau « … veut copier 16 caractères » avec Autoriser / Toujours autoriser / Refuser ; Autoriser copie ; réglage `terminal.clipboard_write` (demander par défaut, toujours, jamais) ; la commande s'exécute dans un nouveau terminal ; 2 tests de non-régression | « Le terminal demande avant d'écrire dans le presse-papiers » |
| 14/12/2026 | A-09 (étape 1), une extension relit sans fin un fichier de 1 Mo du projet (`read_file` en boucle) ; une autre agrandit une table de 50 millions d'éléments | jamais arrêtée : encore en cours au bout de 60 s ; dans l'application, 4,5 s après, la commande suivante répond « “Reread” is still working… », et cela ne finit pas ; la table monte à 405 Mo de mémoire (limite : 64 Mio) | arrêtée à 3,02 s (« it worked too long and was stopped ») ; la commande suivante répond aussitôt ; la table est refusée (« too much memory »), 2,5 Mo de mémoire en pointe | « Les extensions sont bornées en temps réel et leurs tables limitées » |
| 14/12/2026 | A-09 (étape 2), première ouverture de la vue Extensions (3 modules du catalogue à compiler) | 210 ms de calcul dans le fil de l'interface juste après le clic (3 mesures identiques), occupé 9 à 10 échantillons sur 100 | 20 à 30 ms, 4 à 5 échantillons sur 100 ; le catalogue s'affiche pareil | « Les extensions sont compilées hors du fil de l'interface » |
| 14/12/2026 | A-09 (étape 3), une extension écrit une ligne dans son journal puis relit un fichier sans fin (arrêtée au délai), puis une commande qui écrit une ligne et répond | la ligne de la commande arrêtée est perdue ; seule celle de la commande réussie arrive, dans le panneau Sortie, mêlée au reste ; rien dans la fiche de l'extension | les deux lignes sont gardées : fiche de l'extension « Log · 2 lines » (« Reading big.txt again and again », « Answering at once ») et panneau Sortie | « Les journaux des extensions sont gardés et visibles dans leur fiche » |
| 14/12/2026 | A-10, fichier Rust de 50 Mo (926 416 lignes) ouvert avec rust-analyzer, 15 s, puis 100 caractères tapés à la fin ; VYRON seul avec un petit fichier : 172 Mo | `rss` 415 Mo à l'ouverture, 432 Mo après la frappe (243 et 260 Mo pour le fichier, soit 4,9 et 5,2 fois sa taille) ; pic du tas : 7,8 Go, quand arrivent les couleurs des 926 416 lignes (réponse lue puis recopiée), plus 67 Mo de copie du texte à chaque modification pour les marges Git | médiane de 3 essais : 263 Mo à l'ouverture, 297 Mo après la frappe (91 et 125 Mo pour le fichier, 1,8 et 2,5 fois sa taille ; pire essai 311 et 343 Mo) ; pic du tas : 186 Mo ; les couleurs des lignes affichées restent là, et suivent le défilement | « Les gros fichiers ne font plus gonfler la mémoire » |
| 14/12/2026 | A-11 (étape 1), fichier Rust de 50 Mo ouvert avec rust-analyzer, pointeur posé sur le texte, puis 100 caractères tapés à la fin (processeur de tout VYRON, rendu logiciel compris) | au repos 52,8 % (la carte de survol se rouvre toutes les demi-secondes) ; 85 % dans les 5 s après la frappe, fil de l'interface occupé à 100 % pendant la frappe (tête du bloc cherchée sur 926 000 lignes à chaque touche) | au repos 0 % ; 17,6 % après la frappe (11,2 % avec un fichier minuscule) ; le coût par touche ne dépend plus de la taille du fichier (44 ms contre 66 ms pour un fichier minuscule, surtout le rendu logiciel de Xvfb) | « Les lignes collantes et le survol ne travaillent plus à chaque frappe » |
| 14/12/2026 | A-11 (étape 2), fichier JSON d'une seule ligne de 58 millions de caractères, 15 s, puis 100 caractères tapés à la fin de la ligne (processeur de tout VYRON, rendu logiciel compris) | au repos 10,4 % ; 46,2 ms par touche ; 67,6 % dans les 5 s après la frappe ; `rss` 519 Mo après la frappe (la ligne copiée à chaque image pour les occurrences du mot, la minimap et la coloration) | au repos 1,6 % ; 28,6 ms par touche ; 11,4 % après la frappe ; `rss` 243 Mo ; le fichier Rust de 50 Mo reste à 0 % au repos et 16,8 % après la frappe | « Une très longue ligne n'est plus lue en entier à chaque image » |
| 14/12/2026 | A-12, fichier de 5 Mo, 100 caractères tapés, compteur d'images (rendu logiciel compris) | 8 images pendant la frappe (constat) ; puis, compteur en place : 100,7 ms par touche, 215 % dans les 5 s après, 60 images par seconde sans arrêt (indicateur « le serveur réfléchit ») | 342 images pendant la frappe, p50 2,5 ms, p95 8,8 ms ; 67,7 ms par touche ; l'indicateur demande 20 images par seconde | « Des mesures reproductibles et un compteur d'images » |
| 14/12/2026 | A-12, fichier de 50 Mo : frappe puis Ctrl+Fin | images de 1 390 et 1 363 ms (coloration reprise à la ligne 0, puis toutes les lignes du dessus coloriées) ; p95 1 551 ms | plus longue image 176 ms ; p95 4,0 ms ; mémoire après 270 → 239 Mo ; couleurs justes en fin de fichier | idem |
| 14/12/2026 | A-12, ligne JSON de 58 millions de caractères, 100 caractères tapés | p95 272 ms, 49 images pendant la frappe | p95 63,5 ms, 67 images ; 28,0 ms par touche | idem |
| 14/12/2026 | A-12, correction trouvée par la CI : 40 touches tapées vite dans un petit fichier, serveur qui reçoit le texte entier | 40 textes entiers en 0,63 s, un par touche : la complétion et le plan l'envoyaient avant même de savoir si le serveur avait quelque chose à dire (le test sur 2 Mo ne le voyait pas, ses images étant plus lentes que 75 ms) | 11 en 0,63 s, au plus un toutes les 75 ms ; le texte part avec la requête quand il y en a une ; test `whole_texts_go_together_on_a_small_file_too` | « Un serveur de langage qui indexe ne fait plus redessiner la fenêtre sans arrêt » |
| 14/12/2026 | A-13 (étape 1), ouverture de `crates/vyron-ui/src/frames.rs` du dépôt VYRON avec rust-analyzer, cache chaud, 45 s | VYRON 104 à 134 % pendant les annonces d'avancement de rust-analyzer (34 à 44 images par seconde) ; 8 s de processeur pour VYRON sur 45 s ; rust-analyzer et `cargo check` à la priorité de la fenêtre | VYRON 10 à 33 % (une seconde à 61 %), 4 à 16 images par seconde ; 5 s de processeur sur 45 s ; rust-analyzer et ses serveurs de macros à `nice` 10 ; repos après 21 s (25 s avant, selon rust-analyzer) | idem |
