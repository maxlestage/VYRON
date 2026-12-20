# VYRON 3.0 — feuille de route

*VYRON — The IDE that understands your code.*

Cette feuille de route suit [l'audit du 20/12/2026](audit-2026-12.md), demandé par le propriétaire après la feuille de route 2.0 (toute faite, sauf A-18 et C-02, écartés). Sa ligne : **consolider avant d'ajouter**. Rien de nouveau n'entre ici s'il ne sert pas à comprendre le code, à le garder sain dans la durée, ou à rendre sûr ce qui existe.

Ordre : étape A (confiance), puis B (architecture), puis C (comprendre le code), puis D (s'ouvrir). Dans une étape, les points se font dans l'ordre. Un gros point se découpe en étapes, notées dans le point. Chaque point dit ce qui prouvera qu'il est fait ; on mesure ou on reproduit avant, puis après, et chaque correction a son test de non-régression. Les mesures vont dans le journal en bas de ce document.

## Étape A : la confiance

Ce qu'un utilisateur doit pouvoir croire : qu'ouvrir un dépôt ne lance rien, que l'IA ne touche à rien sans lui, que les mises à jour viennent bien de VYRON, et que les contrôles de VYRON disent vrai.

- [x] **A-01 · Un dépôt ne choisit ni les raccourcis ni les mises à jour** (S1, S8). La couche projet (`.vyron/settings.toml`) ne peut plus redéfinir `keybindings` ni `updates`. *Fait quand* : un test montre qu'un projet qui met « Exécuter la sélection dans le terminal » sur `Ctrl+S` et coupe les mises à jour ne change ni l'un ni l'autre, et que le reste de ses réglages s'applique toujours. *Fait le 20/12/2026 : la couche projet perd `keybindings` et `updates`, comme elle perdait déjà `ai`, `terminal` et les programmes de Neovim. Avant : un `.vyron/settings.toml` qui vide `file.save` et met `terminal.run_selection` sur `Mod+S` l'emportait (le test le montrait : `Some("")` au lieu de `Mod+S`). Test : `a_project_never_chooses_the_shortcuts_nor_the_updates`. Le guide des préférences le dit, en trois langues.*
- [x] **A-02 · La clé de signature hors de portée des branches** (S2). La clé `VYRON_UPDATE_KEY` n'est donnée qu'au job de release (étiquette `v*`), dans un Environment GitHub `release`, à un programme compilé avant d'y avoir accès ; plus aucun job de branche ne la reçoit. *Fait quand* : `ci.yml` ne cite le secret que dans le job de release, et le guide de contribution dit comment protéger l'Environment (relecture obligatoire). *Fait le 20/12/2026 : l'étape qui vérifiait la clé à chaque push (ajoutée le matin même avec C-03 de la 2.0, avant que le secret n'existe : la clé n'a jamais été exposée) est retirée du job `rust` ; le job de release prend l'environnement `release`, compile `update_manifest` sans la clé, puis ne donne la clé qu'à ce programme. `ci.yml` ne cite plus le secret que là. Au propriétaire : créer le secret comme secret de l'environnement `release` (Settings › Environments › release) et y ajouter une relecture obligatoire ; le guide de contribution le dit.*
- [ ] **A-03 · Des contrôles justes : le scanner de secrets.** `user:pass`, `••••` (ce que VYRON masque lui-même) et les adresses d'exemple sont des exemples, pas des secrets ; une donnée de test peut être marquée comme telle. *Fait quand* : les 7 faux positifs trouvés dans le dépôt de VYRON par l'audit tombent à 0, sans perdre aucun des vrais cas des tests actuels.
- [ ] **A-04 · L'agent ne touche pas sans relecture à ce qui s'exécute** (S3). Les fichiers qui s'exécutent (`build.rs`, `Cargo.toml`, `package.json`, `Makefile`, `.cargo/`, `.vyron/`, workflows, scripts) passent toujours par la relecture, quels que soient les réglages ; la demande d'accord d'une commande liste les fichiers que l'agent a modifiés ; « Toujours » ne vaut que pour la même commande. *Fait quand* : des tests avec un faux modèle montrent qu'écrire `build.rs` attend un accord, et qu'une commande approuvée « Toujours » ne couvre pas une autre commande.
- [ ] **A-05 · Les secrets ne partent pas chez le modèle** (S4). Lire `.env`, `*.pem`, `*.key` ou un fichier d'environnement privé demande un accord ; les secrets reconnus sont masqués dans ce qui est envoyé ; les commandes de l'agent ne reçoivent pas les variables `*_KEY`, `*_TOKEN`, `*_SECRET`, `*_PASSWORD`. *Fait quand* : un test vérifie chacun des trois.
- [ ] **A-06 · Ouvrir un dossier inconnu ne lance rien** (S5). Mode restreint tant qu'un dossier n'est pas approuvé : pas de serveur de langage, pas de tâches, Git lancé avec `-c core.fsmonitor=` ; un bandeau dit pourquoi et propose d'approuver. Les dossiers déjà ouverts avant cette version restent approuvés. *Fait quand* : un dossier avec un `core.fsmonitor` piégé n'exécute rien à l'ouverture (test), et l'approuver démarre tout.
- [ ] **A-07 · Le reste de la sécurité** : appimagetool et les actions de la CI épinglés et vérifiés (S6) ; Database Studio vérifie le certificat d'un hôte distant par défaut (S7) ; index du catalogue d'extensions signé (S9) ; le client HTTP montre la requête avant d'y mettre une variable d'environnement (S10) ; remplacement du programme par fichier temporaire exclusif (S11) ; pas de clé en `http://` hors de la machine (S12) ; aperçu web sans fichiers cachés (S13) ; manifeste qui expire et seconde clé de secours (S14) ; `cargo deny` dans la CI. *Un point par commit, chacun avec son test.*
- [ ] **A-08 · Les mesures au calme.** Refaire le tableau de l'audit sur une machine sans autre travail, avec le programme de la CI. *Fait quand* : on sait si la médiane des images est passée de 2,4 à 4,2 ms (et, si oui, pourquoi et c'est corrigé), et pourquoi un fichier minifié ouvert coûte 1,4 % au repos (corrigé : 0 %).
- [ ] **A-09 · Moins de travail par touche.** Mesurer ce que coûte chaque touche (55 à 66 ms de processeur aujourd'hui, tous fils confondus) poste par poste, puis réduire. *Fait quand* : le coût par touche est divisé par deux au moins sur le petit fichier et le fichier de 5 Mo, sans perte de fonction.
- [ ] **A-10 · Des tests là où il n'y en a pas** : `vyron-security-toolkit` et `vyron-model-studio` (0 test aujourd'hui), au moins un test par outil, sur ce qu'il calcule.
- [ ] **A-11 · VYRON passe ses propres contrôles.** Après A-03, l'écran Santé de VYRON ouvert sur lui-même atteint au moins **B** (D, 56/100 aujourd'hui), en traitant ce qu'il signale vraiment, pas en le cachant. *Fait quand* : la note et ce qui la compose sont notés dans le journal.

## Étape B : l'architecture

Rendre chaque changement plus sûr et plus rapide à faire, sans changer ce que voit l'utilisateur.

- [ ] **B-01 · Des tâches de fond communes.** Un petit module partagé (lancer, annoncer la progression, annuler, réveiller l'interface) remplace les fils et canaux écrits à la main (95 `thread::spawn`, 62 canaux aujourd'hui), outil par outil. *Mesure* : le nombre de fils lancés à la main, qui baisse à chaque étape.
- [ ] **B-02 · Un seul client HTTP**, avec les mêmes délais, certificats, `User-Agent` et limites partout (12 configurations aujourd'hui).
- [ ] **B-03 · Le plan de travail par domaines.** `Workbench` (149 champs) devient un assemblage de domaines (documents, projet, Git, IA, outils, réglages…) ; `Workbench::run` (1 018 lignes) laisse la place à une table de commandes par domaine. *Une étape par domaine* ; mesure : champs de `Workbench`, lignes de `run`, temps de compilation après une modification de `view.rs`.
- [ ] **B-04 · L'éditeur découpé.** `editor::show` (1 753 lignes, complexité 207) en parties (mise en page, dessin, clavier, souris, minimap, bande d'ensemble), aucune au-dessus de 300 lignes, sans perte de performance (images mesurées avant et après).
- [ ] **B-05 · `vyron-insight` selon le positionnement** : une crate pour comprendre (santé, hotspots, Knowledge Map, graphe, mémoire, radar, tests), une pour la sécurité, une pour les studios ; et `vyron-panel` ne dépend plus de `vyron-ai`.
- [ ] **B-06 · Les grandes tables en données** : les langages de la coloration (`syntax`, 2 565 lignes) et les serveurs de langage (`for_language`, 816 lignes) sortent du code.
- [ ] **B-07 · Des dépendances en moins** : un seul fournisseur de cryptographie (`ring` ou `aws-lc-rs`), moins de crates en plusieurs versions (27 aujourd'hui), taille du programme suivie à chaque version (68 Mo aujourd'hui).

## Étape C : comprendre le code

Ce que VYRON fait et qu'aucun des trois concurrents ne fait nativement, mis au premier plan et poussé plus loin.

- [ ] **C-01 · Recentrer l'interface.** Ce qui comprend le code (Santé, hotspots, Knowledge Map, mémoire du projet, recherche sémantique, agent) passe devant : l'écran d'accueil d'un projet ouvert commence par sa santé, et une entrée « Comprendre » regroupe ces vues. Les studios et petits outils restent, rangés dans « Outils » (rien n'est supprimé). *Fait quand* : chaque vue de compréhension s'ouvre en un clic depuis l'accueil d'un projet, et le guide « Comprendre un projet » le dit, en trois langues.
- [ ] **C-02 · La santé dans la durée.** Chaque jour où le projet est ouvert, VYRON garde en local la note et ses composantes ; l'écran Santé montre la courbe sur 90 jours, et signale quand un hotspot se dégrade (plus de changements, plus de lignes, moins d'auteurs). *Fait quand* : un test sur un dépôt dont l'historique est fabriqué montre la courbe et l'alerte.
- [ ] **C-03 · Comprendre un changement.** Avant un commit ou sur une branche : quels hotspots il touche, quel savoir orphelin, quels tests couvrent les fichiers, ce que la note deviendrait. *Fait quand* : le panneau Git le montre sur un dépôt de test.
- [ ] **C-04 · Publier les mesures.** Le tableau de performances refait par la CI à chaque version et publié sur le site, dans les trois langues.

## Étape D : s'ouvrir

Plutôt que tout refaire soi-même.

- [ ] **D-01 · Agent Client Protocol (ACP)** : accueillir les agents existants (ceux des fournisseurs, en ligne de commande) dans le panneau de l'assistant, avec les mêmes garde-fous que l'agent de VYRON (relecture, accord pour les commandes).
- [ ] **D-02 · Travailler sur une autre machine par SSH** : étudier, puis une première étape (ouvrir un dossier distant, éditer, terminal), l'interface restant locale.

## Journal des mesures

| Date | Point | Avant | Après | Commit |
|---|---|---|---|---|
| 20/12/2026 | Audit | voir [audit-2026-12.md](audit-2026-12.md) : 190 593 lignes, 30 crates, 1 152 tests, 172 fonctions de plus de 100 lignes ; fenêtre en 0,5 s, 177 à 255 Mo, p50 4,1–4,4 ms ; 3 failles élevées ; Santé D 56/100 avec 7 faux positifs | — | « Audit et feuille de route 3.0 » |
| 20/12/2026 | A-01 (S1, S8) | un projet redéfinit `file.save` et `terminal.run_selection`, coupe les mises à jour | raccourcis et mises à jour de l'utilisateur gardés, le reste du projet appliqué ; 26 tests de vyron-settings | « Un dépôt ne choisit ni les raccourcis ni les mises à jour ; clé de signature réservée à la release » |
| 20/12/2026 | A-02 (S2) | la clé de signature donnée à `cargo run` à chaque push de toute branche | donnée seulement au programme de signature déjà compilé, dans le job de release (étiquettes), environnement `release` | même commit |
