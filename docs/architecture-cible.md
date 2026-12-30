# VYRON — audit crate par crate et architecture cible

Fait le 21/12/2026 sur la branche `logiciel` (commit `5fadb9e`), à la demande du propriétaire, après [l'audit du 20/12](audit-2026-12.md) et pendant le point B-01 de [la feuille de route 3.0](feuille-de-route-3.0.md). L'audit du 20/12 regardait VYRON par axes (architecture, qualité, sécurité, positionnement) ; celui-ci le reprend **crate par crate** : ce que chacune fait, ce qui y va bien, ce qui y gêne, et où elle doit aller. Les chiffres viennent de `scripts/chiffres.sh` ([les chiffres du jour](chiffres.md)) et d'une lecture du code ; les points à faire sont reportés dans la feuille de route 3.0 (B-05 précisé, B-08 à B-11 ajoutés).

## Les chiffres à jour

Une analyse extérieure de VYRON, reçue le 21/12, citait 391 commits, 18 crates et une interface (`vyron-ui`) à 86 600 lignes, 54 % du code. Ce sont les chiffres du 13/12, ceux du tableau « Chiffres clés » de [la feuille de route 2.0](feuille-de-route-2.0.md), vers laquelle renvoyaient encore les trois README. Ce jour-là, ils étaient justes ; depuis, la 2.0 a sorti les outils, les studios, la vue de l'éditeur et les panneaux de `vyron-ui` (point A-20).

| Mesure | 13/12 (2.0) | 20/12 (audit) | 21/12 |
|---|---|---|---|
| Commits | 391 | 469 | 509 |
| Crates | 18 | 30 | 30 |
| Lignes de Rust | 160 200 de code | 190 593 dans `src/`, 19 820 dans `tests/` | 192 293 de code, 21 937 de tests à part |
| `vyron-ui` | 86 600 lignes, 54 % | 44 965 lignes | 45 503 lignes, 23 % |
| Fonctions de test | 631 | 1 152 | 1 215 |
| Fils lancés à la main | — | 95 | 48 |

Désormais, les README renvoient à la feuille de route 3.0 et à [la page des chiffres](chiffres.md), refaite par `scripts/chiffres.sh` ; les audits et les feuilles de route gardent les chiffres de leur jour et le disent en tête de leur tableau.

## Ce que dit l'ensemble

**L'architecture tient.** Les couches basses (le texte, Git, les bases de données, l'IA, les mises à jour, le terminal, Neovim) ne dépendent de rien d'autre dans VYRON, ou de `vyron-core` seule. Le découpage d'A-20 a fait passer l'interface de 54 % à 23 % du code. Il ne faut pas tout reprendre, mais finir ce qui a été commencé.

**Trois choses gênent encore**, et toutes trois sont des dépendances qui vont dans le mauvais sens ou des crates qui portent ce qui n'est pas à elles :

1. **`vyron-insight` (32 847 lignes, 54 fichiers) sert à tout.** Elle porte le cœur du positionnement (santé, hotspots, Knowledge Map, mémoire du projet), et aussi la logique de la boîte à outils de sécurité (3 990 lignes), des studios de jeu et de modèles (environ 3 700 lignes et 160 Ko de modèles de projets), du laboratoire web, du client HTTP, du correcteur orthographique et de l'aperçu web. Huit crates en dépendent, dont **`vyron-editor-view`**, qui ne s'en sert que pour quatre petites choses (le correcteur, la mémoire, les requêtes `.http`, les couleurs). Résultat : toucher à un outil de sécurité recompile la vue de l'éditeur. *Depuis le 22/12/2026 (B-05, étapes 1 à 4), la logique des studios de jeu et de modèles et celle de la boîte à outils de sécurité sont dans leurs crates, la sécurité a la sienne, `vyron-security`, et comprendre aussi, `vyron-understand` ; `vyron-insight` fait 8 536 lignes et cinq crates en dépendent. Depuis l'étape 5, le même jour, elle n'existe plus : ses douze derniers modules sont auprès de ce qui s'en sert.*
2. **`vyron-ui` dépend des 27 autres crates** et garde le plan de travail (`Workbench`, 153 champs ; `Workbench::run`, 1 030 lignes), le dessin des menus, des préférences et de la palette (`view.rs`, 7 630 lignes), et les réponses des serveurs de langage (`lsp.rs`, 4 227 lignes). C'est le point B-03. *Depuis le 22/12/2026, B-03 est fait : `Workbench` a 32 champs, dont 18 domaines, et `run` 30 lignes ; `view.rs` et `lsp.rs` sont découpés depuis le 23/12/2026 (B-12 : 370 et 168 lignes, 25 modules).*
3. **Quelques détours de dépendance** : `vyron-panel` (la brique commune des panneaux) tire le client IA (*plus depuis le 22/12/2026, B-05*) ; `vyron-dap` tire tout le client des serveurs de langage pour une seule fonction (`servers::which`, trouver un programme) ; `vyron-database-studio` tire `vyron-git` pour trouver la racine du projet.

**Ce qu'il manque pour que ça ne revienne pas** : une règle écrite des couches, et un test qui la vérifie à chaque envoi (B-08).

## Crate par crate

Pour chacune : son rôle, sa taille (code, et tests à part quand il y en a), ce qui va, ce qui gêne, et la cible. « Couche » renvoie au schéma de la partie suivante.

### Le socle (couche 0)

**`vyron-core`** · commandes, raccourcis, textes traduits, langages des fichiers, chemins, journal · 14 301 lignes, 63 tests.
- Va bien : aucune dépendance interne ; les traductions sont dans un fichier par langue (A-21). Depuis le 23/12/2026 (P0-06 de la 4.0), `safe_file` écrit et relit les dossiers et les onglets, les réglages, les clés, les dossiers refusés, le dictionnaire et les arguments du débogueur : une coupure ne fait rien perdre. Le reste (textes non enregistrés, mémoire du projet, extensions, projets en ligne, historique, index) écrit encore à sa façon, presque toujours en remplaçant le fichier d'un coup ; l'y amener se décidera avec P1-04.
- Gêne : `i18n.rs` fait encore 6 287 lignes (la déclaration de chaque texte, à tenir à la main en face des trois fichiers de langue) ; `command.rs` 1 893 (les 385 commandes en un seul `enum`). `regex_lab`, `emmet`, `json` et `tags` sont des outils plus que des fondations, partagés par l'éditeur, les outils et l'interface.
- Cible : rester le socle. La déclaration des textes vérifiée contre les fichiers de langue (ou générée depuis eux) ; les commandes regroupées par domaine quand B-03 les répartit. Les outils peuvent rester tant qu'ils sont partagés : à revoir après B-05.

**`vyron-editor`** · le moteur de texte : corde équilibrée, sélections, édition, annuler · 7 476 lignes, 83 tests.
- Va bien : aucune dépendance ; tenu par des tests ; supporte une ligne de 65 millions de caractères depuis A-01. Depuis B-09, `Buffer` garde l'état (texte, sélections, lecture seule) dans `buffer.rs`, et chaque famille a son module dans `buffer/` : l'historique, les curseurs multiples, les déplacements, la frappe, les remplacements, la recherche, les lignes, les commentaires, la casse, les mots, les paragraphes. Aucun fichier au-dessus de 1 000 lignes.
- Cible : inchangée. Une nouvelle action va dans le module de sa famille.

**`vyron-git`** · Git par le programme `git` du système · 3 688 lignes, 32 tests. Va bien : couche basse propre, mode restreint (A-06) appliqué à un seul endroit. Depuis le 23/12/2026 (P0-05 de la 4.0), `losable` dit ce que Git ne pourrait pas rendre d'un dossier. Cible : inchangée.

**`vyron-db`** · SQLite, PostgreSQL, MySQL et MariaDB · 3 659 lignes et 437 de tests, 24 tests, plus les vrais serveurs dans la CI. Va bien. Gêne : `lib.rs` fait 2 051 lignes pour trois pilotes. Cible : un module par pilote derrière ce qui leur est commun.

**`vyron-ai`** · la conversation avec un modèle, en flux · 2 286 lignes, 24 tests. Va bien. Gênait : sa propre configuration HTTP, sans les certificats du système ; passe par `vyron-net` depuis B-02. Depuis le 23/12/2026 (P0-03 de la 4.0), `stream` et `embed` ne prennent plus que des textes passés par un masque (`Outgoing`, `OutgoingTexts`).

**`vyron-update`** · mises à jour signées · 828 lignes et 622 de tests. Va bien : signature, expiration, clé de secours (A-07). Cible : inchangée ; passe par `vyron-net` depuis B-02.

**`vyron-terminal`** (1 150 lignes), **`vyron-nvim`** (2 639 et 343 de tests), **`vyron-extension-sdk`** (460) : petites, sans dépendance interne, à garder telles quelles. `vyron-terminal` n'a que 10 tests pour un émulateur : les ajouts y passent par un test.

**`vyron-platform-core`** · les noms que les parties de la plateforme partagent · depuis le 24/12/2026 (P1-02 de la 4.0). Elle contient `ProjectId`, l'identité d'un projet, et, depuis le 26/12/2026 (P1-04), `Changes`, ce qu'un travail a fait aux fichiers, et `TaskId` (P1-06, deuxième séance), l'identité d'une exécution, puis `DocumentId` (P1-05), quel document est ouvert dans la fenêtre, et `permission` (P1-07), la règle qui dit ce qu'un agent, un outil ou la fenêtre peut faire ; elle ne dépend d'aucune autre crate de VYRON. Une identité retrouve ce que VYRON sait d'un projet ; elle ne donne aucun droit. Cible : un nom y entre avec la première partie qui s'en sert, jamais d'avance. Voir [l'architecture de la plateforme](architecture/platform-architecture.md).

**`vyron-event-bus`** · ce qui arrive au projet d'une fenêtre, dit à tous ceux qui l'ont demandé · depuis le 24/12/2026 (P1-03 de la 4.0). Quatre événements : projet fermé, projet ouvert, dossier approuvé et, depuis le 26/12/2026 (P1-04), des fichiers ont changé. Un auditeur qui échoue n'empêche pas les autres d'entendre. Un événement dit un fait, il ne donne aucun droit. Seule `vyron-ui` en dépend : les outils reçoivent un appel de `Tool` (`leave`), sans connaître le bus. Cible : moins de 150 lignes hors tests ; une variante y entre avec son premier auditeur. Voir [les événements](architecture/event-system.md).

**`vyron-sandbox`** · le mur autour d'une commande de l'agent, sous Linux et macOS · depuis le 27/12/2026 (P2-10 et P2-11 de la 4.0). VYRON se relance lui-même, ferme sur lui les murs du noyau, puis devient la commande : rien n'est à installer, et aucune ligne n'est `unsafe`. Elle dit où elle écrit, ce qu'elle lit, et si elle a le réseau ; elle ne sait rien de l'agent. Seules `vyron-agent`, qui la demande, et `vyron-app`, qui la joue, en dépendent. Cible : macOS (P2-11) et Windows (P2-12), sans changer ce qu'en voit l'agent. Voir [le mur](security/sandboxing.md).

**`vyron-journal`** · ce que l'IA a fait et ce que la personne a répondu, dans une base SQLite où une modification se voit · depuis le 27/12/2026 (P1-08 de la 4.0). Elle écrit dans son propre fil, masque les secrets, met de côté un fichier abîmé. Elle ne connaît ni l'agent ni la fenêtre : `vyron-panels` lui dit quoi noter, `vyron-tools` la montre. [Ce qui est gardé, et où](architecture/storage-architecture.md).

**`vyron-workflow`** · les enchaînements d'un projet : format, analyse, secrets, tests, construction en un geste · depuis le 27/12/2026 (P3-01 de la 4.0). Elle lit et vérifie `vyron.workflow.toml` en entier, puis lance ses étapes par `process::run`, ensemble quand elles ne s'attendent pas, jusqu'au premier échec. Elle refait aussi une version gardée, dans une copie du projet à son commit (P3-17). Elle ne connaît ni la fenêtre ni la confiance : `vyron-tools`, qui la montre, demande avant. [Les enchaînements](platform/workflow-engine.md).

**`vyron-artifacts`** · ce que les étapes ont fabriqué, version par version, chacune nommée d'après son contenu · depuis le 28/12/2026 (P3-16 de la 4.0). Elle copie, compare, vérifie, rend et nettoie ; un contenu modifié est refusé. Chaque version dit d'où elle vient : commit, commandes, outils (P3-17). Elle ne sait rien des étapes ni de la fenêtre : `vyron-workflow` lui donne les fichiers, `vyron-tools` les montre. [Les fichiers gardés](platform/artifacts.md).

**`vyron-ssh`** · un projet sur une autre machine · depuis le 27/12/2026 (P1-11 de la 4.0). Elle lance le `ssh` du système et parle SFTP à travers lui : aucune cryptographie ici, rien à installer là-bas. Ce que répond un serveur est borné, et un serveur qui ment n'est plus écouté. Elle garde aussi ici, avec la porte de `vyron-filesystem`, la copie des fichiers ouverts, et y envoie ce que vous changez (`mirror`). Elle apporte aussi à la fenêtre les questions de `ssh` (`ask`). En dépendent `vyron-ui`, qui ouvre ces dossiers, et `vyron-app`, que `ssh` relance pour poser une question. Voir [un projet sur une autre machine](architecture/remote-projects.md).

**`vyron-container`** · le conteneur de développement que décrit un projet · depuis le 28/12/2026 (vu par l'audit de la 4.0). Elle lit `devcontainer.json` en entier, dit tout ce qu'il demande à l'ordinateur, puis fait, démarre, arrête et supprime le conteneur avec le `docker` du système. Elle va chercher elle-même les outils que la description ajoute (*features*), avec le client web commun (`vyron-net`), et les donne à Docker. Avec Compose, elle lit ce que demandent tous les conteneurs du projet, et les démarre ensemble. Elle sait aussi comment y lancer un programme et finir ce qu'il a lancé, et garde la liste des conteneurs rejoints (`Rooms`). Elle ne connaît ni la fenêtre ni la confiance : `vyron-tools`, qui montre la fenêtre, demande avant. Voir [lancer un programme](architecture/runs.md).

### Les services (couche 1)

**`vyron-settings`** · réglages en couches, thèmes, raccourcis · 2 585 lignes, 27 tests. Va bien : la couche projet ne peut plus toucher aux raccourcis ni aux mises à jour (A-01). Depuis le 23/12/2026 (P0-06 de la 4.0), un fichier d'état abîmé est repris depuis sa copie d'avant, sauf les droits retirés entre-temps, et la fenêtre le dit. Cible : inchangée.

**`vyron-filesystem`** · arbre du projet, lecture et écriture, enregistrement atomique, travailleur de fond · 3 804 lignes, 45 tests. Va bien. Cible : son travailleur passe aux tâches communes (B-01, 3 fils). Depuis le 23/12/2026 (P0-05 et P0-06 de la 4.0), `copies` garde ce que l'agent change ou efface, pour le retrouver après la fermeture ; `inside` est le seul endroit qui dit si un chemin reste dans le projet. Depuis le 24/12/2026 (P1-02), `projects` dit quel projet est un dossier, même renommé ou déplacé : ce que VYRON garde d'un projet porte son identité, plus son chemin. Depuis le 26/12/2026 (P1-04), `door` est la seule porte par où l'on écrit dans un projet : la place vérifiée, les versions gardées, ce qui a été fait rendu une fois. Ce qu'elle seule appelle dans `inside` et `ops` n'est plus visible des autres crates, et le test `one_door_to_write.rs` lit les sources pour qu'il n'y ait pas d'autre chemin. Depuis P1-05, `DocumentAt` dit un document et la version de son texte : la crate voit pour cela `vyron-editor`, plus bas qu'elle, et `vyron-markdown` la voit à son tour.

**`vyron-highlight`** · la coloration, un petit analyseur par langage · 4 951 lignes, 13 tests. Gêne : `syntax` est une table de 2 565 lignes en code (B-06) ; 13 tests pour 70 langages. Cible : la table en données ; un test par famille de langages. *Fait le 22/12/2026 (B-06) : les langages sont dans `languages.toml`, lu à la construction, et un test vérifie les couleurs annoncées de chacun.*

**`vyron-lsp`** · le protocole des serveurs de langage · 4 209 lignes et 745 de tests. Gêne : `servers::for_language` est une table de 816 lignes (B-06) ; `which` (trouver un programme) y vit alors que `vyron-dap` en a besoin. Cible : la table en données ; `which` dans `vyron-core` (B-10). *La table est faite le 22/12/2026 (B-06) : les serveurs sont dans `servers.toml`, lu à la construction. `which` est dans `vyron-core` depuis B-10.*

**`vyron-dap`** · le protocole des débogueurs · 1 009 lignes et 572 de tests. Gêne : dépend de `vyron-lsp` pour `which` seulement ; 7 fils écrits à la main. Cible : ne dépend plus que de `vyron-core` (B-10) ; ses fils passent aux tâches communes (B-01). *Fait le 22/12/2026 : il ne dépend que de `vyron-core`, où sont aussi les messages encadrés que les deux protocoles partagent ; et, depuis le 28/12/2026, de `vyron-platform-core` (l'identité d'une exécution, qui marque un débogueur lancé dans un conteneur).*

**`vyron-acp`** · le protocole des agents externes (ACP, version 1) : un agent qui est un programme à part, démarré par VYRON, et les messages échangés avec lui · depuis le 23/12/2026 (D-01). Cible : ne dépend que de `vyron-core`, et ne décide de rien ; les garde-fous sont dans `vyron-agent`, qui répondra à ce que l'agent demande. Depuis P0-11 de la 4.0, il lit aussi les façons de se connecter à l'agent et ce que l'agent dit de ses modes.

**`vyron-collaboration`** · ce que VYRON et le serveur d'une équipe se disent, et la clé de chaque ordinateur · depuis le 29/12/2026 (P6-02 et P6-04 de la 4.0). Les mêmes types des deux côtés, sans rien qui dessine ni qui garde. Elle signe par `vyron-update`, la seule cryptographie du programme.

**`vyron-server`** · [le serveur d'une équipe](platform/server.md), un second programme · depuis le 29/12/2026 (P6-01). SQLite pour ce qu'il garde, axum pour répondre. Il est dans la couche d'assemblage, à côté de `vyron-app`, et ne connaît rien de l'interface.

**`vyron-worker`** · [l'exécuteur d'une équipe](platform/server.md#les-exécuteurs), un troisième programme · depuis le 29/12/2026 (P6-07). Il demande du travail au serveur et le fait avec `vyron-workflow`, sur une copie propre du projet. Dans la couche d'assemblage lui aussi.

**`vyron-forge`** · les comptes et les listes de projets sur GitHub, GitLab, Gitea, Forgejo, Bitbucket et Azure DevOps, serveurs d'entreprise compris : à qui est un jeton, ce qu'il permet quand le serveur le dit, vos projets page par page (P0-17). Le jeton n'est lu qu'à un endroit (`http.rs`), ne part que vers son serveur, et aucun renvoi n'est suivi. Télécharge aussi un gros fichier Git LFS à la demande (`lfs.rs`, P0-19), que `vyron-git` met à sa place : la crate ne dépend que de ces deux-là, `vyron-net` et `vyron-git`. Une même série d'essais passe sur un faux serveur de chaque sorte. Bitbucket (le site et le serveur d'entreprise, qui n'ont que le nom en commun) et Azure DevOps sont derrière le même `Forge` depuis P0-20. Depuis P3-20, elle suit aussi la CI ([`runs`](platform/remote-pipelines.md)) : un même `Connector` pour GitHub, GitLab, Gitea et Forgejo. Aucun vrai compte n'a encore été essayé, sur aucun de ces sites.

**`vyron-deps`** · dépendances, versions, vulnérabilités · 1 818 lignes, 10 tests. Passe par `vyron-net` depuis B-02 ; cible : inchangée.

**`vyron-extensions`** · le bac à sable WebAssembly, le catalogue · 2 031 lignes et 1 082 de tests. Va bien : c'est l'un des points forts de VYRON (permissions déclarées, index signé). Dépend de `vyron-update` pour vérifier les signatures : la vérification pourrait vivre dans une petite crate commune, mais le gain est faible, à garder ainsi.

**`vyron-agent`** · l'agent, ses outils confinés, la relecture · 4 869 lignes et 527 de tests, 42 tests. Va bien : les garde-fous d'A-04 et A-05 sont testés. Gêne : dépend de `vyron-insight` pour le résumé du projet, Test Radar, la mémoire et le masquage des secrets. Cible : ne dépend que de la future crate « comprendre » (B-05). *Depuis le 22/12/2026 (B-05, étape 3), le masquage des secrets vient de `vyron-security` ; la cible devient : ne dépend que de « comprendre » et de `vyron-security`. Atteinte le même jour avec l'étape 4 : `vyron-agent` ne dépend plus de `vyron-insight`.* Depuis le 23/12/2026 (D-01, étape 2), le module `aside` copie le projet pour un agent externe et compare à la fin ; le module `external` (P0-09 de la 4.0) y fait travailler cet agent par `vyron-acp`, répond à ce qu'il demande et rapporte ce qu'il propose. Le module `door` (P0-03 de la 4.0) est la seule porte vers un modèle : il masque avec `vyron-security`, et ne rend les vrais secrets qu'à une réponse qui devient du code. Avec P0-11 de la 4.0, `external::check` essaie un agent depuis les réglages, dans un dossier vide et sans rien du projet, et c'est le seul endroit où l'on s'y connecte ; `known` est la liste, vide pour l'instant, des agents que VYRON saurait proposer. Le module `before_run` (P0-05 de la 4.0) fait copier, avant une commande, ce qu'elle pourrait perdre, et demande à la personne en nommant ce qui n'a pas de copie.

**`vyron-understand`** · ce que VYRON comprend d'un projet en le lisant : son code, son histoire, son équipe · 10 157 lignes, 65 tests. Née le 22/12/2026 de B-05, avec dix-sept modules : la santé du projet et ce qu'elle lit (hotspots, Knowledge Map, Code Radar, Test Radar), le graphe du projet, le résumé pour l'IA, la mémoire, les tours, le journal, la CI, le build, l'observatoire, le poids du dépôt, le changelog et les notes de release (son exemple `release_notes` sert à la CI et à `scripts/release.sh`). Dépend de `vyron-core`, `vyron-net`, `vyron-git` et, dans sa couche, de `vyron-security`, `vyron-deps` et `vyron-filesystem`. C'est ce que les vues de l'étape C utiliseront. Cible : inchangée.

**`vyron-security`** · ce qui garde un projet sûr, lu dans son code et ses sites, jamais en attaquant · 6 459 lignes, 40 tests. Née le 22/12/2026 de B-05 : secrets du code et de l'historique Git, failles du code, modèle de menaces, audit d'un site, décodeur, caractères trompeurs. Dépend de `vyron-core`, `vyron-net`, `vyron-git` et, dans sa couche, de `vyron-filesystem` (lister les fichiers du projet) ; `vyron-agent`, de la même couche, s'en sert pour masquer les secrets, et `vyron-understand` pour les secrets que trouve Code Radar (les rapports de bogue, eux, s'en servent depuis `vyron-panels`) : des liens entre services, sans remontée, inscrits sous le schéma. Cible : inchangée.

**`vyron-insight`** · tout ce que VYRON apprend en lisant un projet · 32 847 lignes, 209 tests, 17 fils écrits à la main. C'est la crate la plus grosse après l'interface et la seule dont le contenu ne suit pas le positionnement. Cible (B-05, précisé) :
- **`vyron-understand`** (« comprendre ») : `health`, `hotspots`, `knowledge`, `graph`, `memory`, `radar`, `test_radar`, `brief`, `tours`, `journal`, `pipeline`, `build_flow`, `release`, `changelog`, `observatory`, `repo_weight` — ce que les vues de l'étape C utiliseront. *Fait le 22/12/2026, avec `runs`, passé dans `vyron-forge` le 28/12/2026 (P3-20).*
- **`vyron-security`** : `security`, `secrets`, `secret_history`, `threat`, `websec`, `seclab`, `decoder`, `unicode`, et `toolkit`, qui part dans `vyron-security-toolkit`. *`toolkit` y est depuis le 22/12/2026 ; `vyron-security` existe depuis le même jour, avec ses huit modules.*
- **les studios emportent leur logique** : `game` et `game_templates` dans `vyron-game-studio` ; `models`, `ml_data`, `ml_runs` et `model_templates` dans `vyron-model-studio`. *Fait le 22/12/2026.*
- **le reste là où il sert** : `spell` et `colors` dans `vyron-editor-view` ; `http` (le client des fichiers `.http`) auprès de sa vue, `runs` (la CI) dans `vyron-understand`, puis dans `vyron-forge` (P3-20) ; `live`, `notebook`, `ports`, `logs`, `data`, `env`, `playground`, `assist`, `bug_report` auprès de leurs vues (`vyron-tools`, `vyron-panels`) ou de l'application. *Fait le 22/12/2026 : `spell` (devenu `spelling`) et `colors` dans `vyron-editor-view` ; `http` coupé en deux, la lecture dans `vyron-editor-view` et l'envoi dans `vyron-panels` ; `logs`, `data`, `env`, `playground`, `ports` dans `vyron-tools` ; `notebook` (devenu `ipynb`), `assist`, `bug_report`, `live` dans `vyron-panels` plutôt que dans l'application, qui ne grossit pas ; le lecteur de CSV dans `vyron_core::csv`.*
- **les aides que plusieurs groupes partagent descendent avant eux**, faute de quoi une crate d'arrivée dépendrait en retour de `vyron-insight` (un cycle, que Cargo refuse) : `pattern::fixed` dans `vyron-core` (fait le 22/12/2026, avec son test, qui compile les motifs de toutes les crates) ; `assist::Severity` avant `vyron-security` (fait : `vyron_core::severity`) ; `playground::find` et `kill_tree` avant `vyron-understand` (fait : `vyron_core::process`) ; le décodage des PNG dans `vyron_panel::image` (fait).
Une étape par groupe, sans rien changer pour l'utilisateur ; à la fin, `vyron-insight` n'existe plus. *C'est fait depuis le 22/12/2026 (B-05, étape 5).*

### Les briques d'interface (couche 2)

**`vyron-panel`** · ce que partagent les panneaux : couleurs, icônes, cadre d'un outil, tâches de fond · 1 898 lignes, 13 tests. Va bien : le module `task` de B-01 y vit, avec un faux hôte pour les tests. Gêne : dépend de `vyron-ai` pour `ai_job` (une question au modèle). Cible : `ai_job` passe dans `vyron-panels` ou derrière l'hôte (`Host`), et `vyron-panel` ne dépend plus que du socle (B-05). *Fait le 22/12/2026 (B-05, étape 6) : `ai_job` reste ici, derrière l'hôte ; il ne connaît que les morceaux d'une réponse (`Piece`), que l'application tire des événements de `vyron-ai`. 2 003 lignes, 15 tests. `vyron-panel` lit encore quatre services, `vyron-filesystem`, `vyron-settings`, `vyron-highlight` et, depuis P3-20, `vyron-forge` (quel serveur, quel compte), comme les couches le permettent.*

**`vyron-editor-view`** · ce que l'éditeur calcule et dessine hors du plan de travail · 12 811 lignes, 85 tests. Va bien : `editor::show` est découpée en seize modules, aucune fonction au-dessus de 300 lignes (B-04, fait le 22/12/2026). Gêne : dépend de `vyron-insight` pour quatre usages et de dix crates en tout. Cible : plus de `vyron-insight` (B-10) ; les réponses des serveurs de langage qui sont encore dans `vyron-ui/src/lsp.rs` (4 227 lignes) y descendent avec B-03. *Depuis le 22/12/2026 (B-05, étape 5) : 15 912 lignes, 96 tests, plus aucune dépendance vers `vyron-insight` ; le correcteur, ses dictionnaires, les couleurs et la lecture des fichiers `.http` y vivent.*

**`vyron-markdown`** (1 611 lignes, 4 tests) et **`vyron-nvim-view`** (1 762 lignes, 4 tests) : bien placées ; peu de tests pour leur taille (B-11).

### Les vues (couche 3)

**`vyron-tools`** · les outils qui lisent un projet, chacun dans sa fenêtre · 20 175 lignes, 29 fichiers, **26 tests** : la plus grosse crate avec le moins de tests par ligne. Va bien : chaque outil est derrière le même `Tool`, ses fils passent par les tâches communes (B-01). Cible : au moins un test par outil sur ce qu'il montre, avec le faux hôte de `vyron-panel` (B-11) ; ne dépend plus que de `vyron-understand`, `vyron-security` et du socle. *Depuis le 22/12/2026 (B-05, étape 5) : 23 762 lignes, 52 tests ; cinq outils portent leur logique (`logs`, `data`, `env`, `playground`, `ports`). Color Studio lit les couleurs dans `vyron-editor-view`, où ce document les a placées : c'est une dépendance de plus, vers une brique, que la cible ci-dessus ne prévoyait pas ; à revoir si l'on veut l'éviter (couper `colors` entre la notation et l'outil).*

**`vyron-panels`** · Git, historique, terminal, débogueur, assistant, agent, extensions · 5 963 lignes, 16 tests, 15 crates en dépendance. Cible : un test par panneau sur ce qu'il garde (B-11) ; les dépendances suivent B-05. *Depuis le 22/12/2026 (B-05, étape 5), 9 152 lignes et 36 tests : elle porte aussi la lecture des carnets (`ipynb`), l'envoi des requêtes `.http`, ce que les outils d'IA lisent dans les réponses (`assist`), le rapport de bogue et le serveur de l'aperçu web (`live`), dont les fenêtres sont dans `vyron-ui` ; elle dépend pour cela de `vyron-net` et de `vyron-security`.*

**Les studios** : **`vyron-database-studio`** (2 471 lignes, **2 tests**), **`vyron-game-studio`** (2 230 lignes, 7 tests, avec sa logique depuis B-05), **`vyron-model-studio`** (4 703 lignes, 20 tests, avec sa logique depuis B-05), **`vyron-security-toolkit`** (6 524 lignes, 41 tests, avec sa logique depuis B-05 ; ne dépend plus de `vyron-insight`). Cible : chacun porte toute sa logique (B-05) et a au moins un test par écran (B-11) ; `vyron-database-studio` ne dépend plus de `vyron-git` (B-10, fait le 22/12/2026).

### L'assemblage (couche 4)

**`vyron-ui`** · la fenêtre, le plan de travail, les menus, la palette, les préférences · 45 503 lignes et 16 575 de tests, 364 tests, 29 crates en dépendance (`vyron-forge` depuis le 23/12/2026, pour les comptes et la liste des projets en ligne). Va bien : les tests de l'interface sont rangés par domaine (A-22). Cible : B-03, `Workbench` en domaines (documents, projet, Git, IA, outils, réglages, langage), chacun avec son état et sa table de commandes ; `view.rs` en morceaux (`settings_rows` 645 lignes, `palette_items` 588) ; `lsp.rs` dans `vyron-editor-view`. Mesure : champs de `Workbench`, lignes de `run`, temps de compilation après une modification de `view.rs`. *Fait le 22/12/2026 pour les domaines (`src/domains/`, et `Domain::of` pour les commandes) ; et le 23/12/2026 pour `view.rs` et `lsp.rs` (`src/view/`, `src/lsp/`).*

**`vyron-app`** · le programme · 504 lignes. Cible : inchangée.

## L'architecture cible

Cinq couches. Une crate ne dépend que de crates de sa couche ou des couches en dessous ; dans la même couche, seulement si le schéma le dit.

```
4  assemblage   vyron-app ─▶ vyron-ui (plan de travail par domaines)
                vyron-server (un second programme : la fenêtre ne le contient jamais)
                vyron-worker (un troisième : il travaille pour une équipe)
                   │
3  vues         vyron-tools · vyron-panels · vyron-database-studio
                vyron-game-studio · vyron-model-studio · vyron-security-toolkit
                   │
2  briques      vyron-panel (sans IA) · vyron-editor-view · vyron-markdown · vyron-nvim-view
                   │
1  services     vyron-understand · vyron-security · vyron-agent · vyron-lsp · vyron-dap
                vyron-acp · vyron-extensions · vyron-deps · vyron-filesystem · vyron-settings · vyron-highlight
                vyron-forge · vyron-journal · vyron-ssh · vyron-workflow · vyron-artifacts
                vyron-container · vyron-collaboration
                   │
0  socle        vyron-core · vyron-editor · vyron-git · vyron-db · vyron-ai · vyron-update
                vyron-terminal · vyron-nvim · vyron-extension-sdk · vyron-net (B-02)
                vyron-platform-core · vyron-event-bus · vyron-sandbox
```

Liens acceptés dans une même couche, depuis B-05 : entre services, `vyron-security` → `vyron-filesystem` (lister les fichiers du projet), `vyron-agent` → `vyron-security` et `vyron-journal` → `vyron-security` (masquer les secrets), `vyron-ssh` → `vyron-filesystem` (la copie s'écrit par la porte), `vyron-understand` → `vyron-security` (les secrets que trouve Code Radar), `vyron-understand` → `vyron-deps` et `vyron-filesystem` (la santé lit les dépendances, tout lit les fichiers du projet), `vyron-agent` → `vyron-understand` (le résumé du projet, la mémoire, Test Radar, qui utilise quoi), `vyron-understand` → `vyron-highlight` (reconnaître les noms, les textes et les commentaires ; P2-04), `vyron-workflow` → `vyron-artifacts` (garder ce qu'une étape fabrique ; P3-16) et `vyron-understand` (les règles qu'un projet donne à son architecture), `vyron-extensions` → `vyron-filesystem` (quels fichiers gardent des secrets ; P4-02e) et `vyron-settings` (les thèmes qu'une extension apporte ; P9-07) et, depuis le 23/12/2026 (P0-09 de la feuille de route 4.0), `vyron-agent` → `vyron-acp` (l'échange avec un agent externe). S'y ajoutent les liens qui existaient sans être écrits ici, relevés le 22/12/2026 par le test des couches : `vyron-agent` → `vyron-filesystem` (les fichiers du projet, là aussi) ; dans le socle, `vyron-ai` et `vyron-update` → `vyron-net` (le seul client HTTP, B-02) et, depuis le 24/12/2026 (P1-03 de la 4.0), `vyron-event-bus` → `vyron-platform-core` (l'identité du projet dont parle un événement) et, depuis le 26/12/2026 (P1-06), `vyron-core` → `vyron-platform-core` (l'identité d'une exécution) ; entre briques, `vyron-markdown` et `vyron-editor-view` → `vyron-panel` (couleurs, icônes, tâches de fond) et `vyron-editor-view` → `vyron-markdown` (l'aperçu) ; à l'assemblage, `vyron-app` → `vyron-ui` et `vyron-worker` → `vyron-server` (ses tests seulement : un vrai serveur lui donne son travail ; P6-07).

Le test `crates/vyron-core/tests/layers.rs` lit ce schéma, puis les `Cargo.toml` : une crate absente du schéma, un lien qui monte, ou un lien de même couche qui n'est pas dans sa liste, et la CI échoue.

Quatre règles qui vont avec :

1. **Les couches sont vérifiées** (B-08) : un test lit les `Cargo.toml` des crates et refuse toute dépendance vers une couche au-dessus. Il n'y a plus d'écart : `vyron-panel` → `vyron-ai` et `vyron-editor-view` → `vyron-insight` ont disparu le 22/12/2026 avec B-05, `vyron-dap` → `vyron-lsp` le même jour avec B-10. La liste des exceptions du test est vide, et doit le rester.
2. **Une seule façon de faire les choses communes** : les tâches de fond (`vyron_panel::task`, B-01), le client HTTP (`vyron-net`, B-02), l'hôte des panneaux (`Host`) pour parler à la fenêtre.
3. **Une crate se juge à ce qu'elle sert** : comprendre le code (`vyron-understand`), le garder sûr (`vyron-security`), l'écrire (`vyron-editor`, `vyron-editor-view`, `vyron-lsp`, `vyron-agent`) ; ce qui n'en relève pas va dans un studio ou un outil, qui pourront devenir des extensions un jour sans rien changer au reste.
4. **Un fichier que VYRON garde survit à un changement de version**, dans les deux sens (P1-01 de la 4.0) :
   - il a un numéro ; sans numéro, c'est le premier format. Un numéro plus grand que celui qu'on connaît : le fichier n'est pas touché, et une phrase le dit (`sf_kept_newer`). Les réglages, lus un par un, n'en ont pas besoin ;
   - ce qu'on ne connaît pas est gardé tel quel (`rest`, `#[serde(flatten)]`) et ne décide de rien ;
   - un champ nouveau a une valeur par défaut, et ne change pas le numéro. Le numéro monte seulement si une version plus ancienne se tromperait en lisant : un champ qui change de sens, une valeur de plus dans une liste fermée ;
   - un index ou un journal, relu ligne à ligne ou refait, n'a pas de numéro : s'il change de forme, il prend un autre nom de fichier ;
   - une migration écrit le nouveau fichier, le relit, laisse l'ancien, et peut être refaite ;
   - baisser une limite efface des données : les notes de version le disent ;
   - un fichier nouveau a son cas dans `crates/vyron-ui/tests/workbench/versions.rs`, et un exemple dans `crates/vyron-ui/tests/kept/`.

## Ce que cela ajoute à la feuille de route

- **B-05 précisé** : la répartition de `vyron-insight` ci-dessus, une étape par groupe (studios, boîte à outils, sécurité, comprendre, le reste) ; `vyron-panel` sans `vyron-ai`.
- **B-08 · Les couches vérifiées** : le test des couches, avec ses exceptions qui ne peuvent que diminuer.
- **B-09 · Le moteur de texte rangé** : `buffer.rs` (5 467 lignes) en modules par famille, aucun au-dessus de 1 000 lignes, la même API et les mêmes tests. *Fait le 22/12/2026.*
- **B-10 · Les détours supprimés** : `which` dans `vyron-core`, `vyron-dap` sans `vyron-lsp`, `vyron-editor-view` sans `vyron-insight`, `vyron-database-studio` sans `vyron-git`. *Fait le 22/12/2026.*
- **B-11 · Des tests à la mesure des vues** : au moins un test par outil de `vyron-tools`, par panneau de `vyron-panels` et par écran de studio, sur ce qu'il montre, avec le faux hôte.

L'analyse extérieure proposait aussi de pousser l'intelligence du projet, un agent plus autonome, des extensions stables et un écosystème. C'est déjà l'objet des étapes C (comprendre le code) et D (s'ouvrir), dans cet ordre, une fois l'architecture consolidée.
