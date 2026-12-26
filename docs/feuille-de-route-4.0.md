# VYRON 4.0 — feuille de route

*VYRON — Beyond the IDE.*

**Où on en est** : 0/15 de vos premiers travaux · **en cours** : P0-01 (écrit ; reste à publier à la main sur chaque site), P0-11 (écrit ; reste l'essai avec deux vrais agents), P0-12 (sous Windows, tout passe ; sous macOS, reste l'interface), P0-17 (écrit ; reste à essayer sur de vrais comptes), P0-18 (écrit ; reste un historique à récupérer depuis un vrai site), P0-19 (écrit, gros fichiers LFS compris ; reste à essayer sur de vrais serveurs), P0-20 (écrit ; reste à essayer sur de vrais comptes) · **phase 1 commencée** : P1-01, P1-02 et P1-03 (écrits ; reste à les passer sous macOS), P1-04 (première séance faite). *Cette ligne change avec chaque ligne du journal, en bas.*

Cette feuille de route suit [la vision de la plateforme](architecture/vision-plateforme.md), votre document du 23/12/2026. Il décide de l'ambition, des domaines, des règles et de l'ordre des phases ; cette page le découpe en travaux assez petits pour être faits, prouvés et livrés un par un. Sa ligne : **faire évoluer ce qui existe, jamais réécrire**.

**Et la 3.0 ?** Elle n'est pas remplacée. La phase 0 termine la 3.0, sauf D-02 (le travail par SSH, c'est-à-dire sur une autre machine), fait en fin de phase 1 : [sa feuille de route](feuille-de-route-3.0.md) reste ouverte pour ce seul point jusqu'à P1-12. D-01 y est coché en même temps qu'ici. La 4.0 proprement dite commence à la phase 1.

## Comment lire cette page

- **Un code** : `P0-01` est le premier point de la phase 0. Ce n'est pas la « priorité P0 » de votre document, qui classait des crates.
- **La taille** est un ordre de grandeur, pas un délai : *petite*, une séance de travail ; *moyenne*, quelques séances. Aucune date n'est promise.
- **L'ordre** : les phases dans l'ordre, et les points dans l'ordre à l'intérieur d'une phase. Un défaut qui fait perdre quelque chose passe toujours devant. Comme vous l'avez écrit, certaines phases pourront avancer en parallèle une fois leurs fondations stables ; la page le dira à ce moment-là.

**Vaut pour chaque point, sans être répété** : on mesure ou on reproduit avant, puis après ; chaque correction a son test ; les textes et le guide sont à jour en français, anglais et espagnol ; la CI est verte sur Linux, Windows et macOS ; une ligne s'ajoute au journal, en bas. Quand un point fixe un contrat, une page courte l'explique dans `docs/`, écrite avec lui et jamais à sa place.

**Dans quel langage** : depuis le 24/12/2026, à votre demande, Rust, Rythme, Go, Python et Shell servent tous à la suite. Chaque nouvelle partie prend celui qui la rend plus rapide à écrire et plus précise ; Rythme ne sert donc plus seulement au site. Ce qui existe n'est pas réécrit. [Qui fait quoi](guides/fr/contribute.md#dans-quel-langage-écrire).

### Les mots de cette page

Crate, couche, contrat, événement, bac à sable, artefact et P95 sont expliqués [au début de la vision](architecture/vision-plateforme.md#quelques-mots-une-fois-pour-toutes). S'y ajoutent :

- **Commit** : un enregistrement daté des changements, dans Git. **Publier** l'envoie sur le site Git.
- **CI** : les contrôles automatiques lancés à chaque envoi. « Verte » veut dire que tout est passé.
- **Workflow**, ou **pipeline** : un enchaînement d'étapes automatiques. Ici, « workflow » pour ceux de VYRON, « pipeline » pour ceux des sites Git.
- **Jeton** : une clé d'accès, créée sur un site, qui remplace votre mot de passe.
- **Trousseau** : le coffre à mots de passe de votre ordinateur.
- **Index** : un répertoire préparé d'avance, qui évite de tout relire à chaque recherche.
- **SQLite** : une petite base de données rangée dans un seul fichier, sans serveur.
- **LFS** : la façon qu'a Git de garder les très gros fichiers à part.
- **MCP** : une façon commune de brancher des outils sur une IA.

## Vos quinze premiers travaux, et leurs nouveaux codes

Dans la 3.0, D-02 désigne déjà le travail par SSH. Vos quinze travaux ont donc reçu d'autres codes.

| Dans votre document | Ici | Fait |
|---|---|---|
| D-01 · Protocole des agents externes | P0-09, P0-10, P0-11 (le D-01 de la 3.0) | En partie |
| D-02 · Architecture officielle | La vision ; chaque nouvelle brique entre dans le schéma vérifié avec son point | Quand vous aurez confirmé la vision |
| D-03 · Contrats de `vyron-platform-core` | P1-02, P1-07, P1-09 | En partie |
| D-04 · Événements de `vyron-event-bus` | P1-03, P1-04, P1-08 | En partie |
| D-05 · Test des dépendances | Existe déjà ; complété en P1-09 | En partie |
| D-06 · Context Builder | P2-01, P2-02 | Non |
| D-07 · Les cinq niveaux d'autonomie | P2-07 à P2-12 (le niveau 4 s'ouvre avec P2-10, P2-11 et P2-12), puis P2-18 pour le niveau 5 | Non |
| D-08 · Orchestrateur multi-agents | P2-18 | Non |
| D-09 · Isolation des missions | P2-09 à P2-12 | Non |
| D-10 · Moteur de workflows | P3-01, P3-02, P3-03 | Non |
| D-11 · Format des workflows | P3-01 | Non |
| D-12 · Build Center et Test Center | P3-10, P3-11, P3-12 | Non |
| D-13 · SDK et API d'extensions | P4-01, P4-02 | En partie |
| D-14 · Identity et Collaboration | Phase 5 | Non |
| D-15 · Serveur et ses interfaces | Phases 6 et 7 | Non |

## Phase 0 : terminer ce qui est ouvert

Finir la 3.0, corriger ce qui peut vous nuire, préparer une première version.

**Critère de sortie, le vôtre** : aucun problème critique connu dans les parcours principaux. *Ce qui le prouvera* : P0-01 à P0-13 cochés, et la suite de tests complète verte sur les trois systèmes. P0-14 et P0-15 s'ajoutent à votre critère, parce qu'une première version en a besoin : un programme qu'on peut reconnaître, et un chemin de publication déjà parcouru. P0-16 à P0-21 ne retiennent pas la sortie ; ils peuvent avancer à côté de la phase 1.

**L'ordre** : D-01, votre premier travail, passe après P0-01, déjà commencé à votre demande, et après les défauts P0-02 à P0-08, parce que les agents externes s'appuient sur les mêmes garde-fous. La suite des projets en ligne avance en même temps que les agents externes, comme vous l'avez décidé.

### En cours

- [ ] **P0-01 · Projets en ligne : ouvrir, modifier, publier sans cloner.** *Ce qui change* : vous donnez l'adresse d'un dépôt GitHub, GitLab, Gitea ou Forgejo ; il s'ouvre, vous modifiez, vous publiez sur une nouvelle branche après avoir relu. VYRON garde une copie légère sur l'ordinateur : ce qui n'est pas publié n'existe que là, et l'écran le dit. *Déjà là* : l'étude est faite, le travail est commencé. *Fait quand* : les essais automatiques passent avec un faux serveur, le jeton n'apparaît dans aucun fichier ni journal, et une publication à la main réussit sur chaque type de site. Il faudra vos comptes, ou des comptes d'essai ; sans eux, le point reste ouvert et le site concerné est marqué « non essayé ». *Taille* : moyenne, déjà découpée. *Où on en est* : tout est écrit et relu, et les essais avec un faux serveur passent. De vrais projets publics de GitHub, GitLab et Gitea s'ouvrent. Reste la publication à la main : les quatre sont « non essayés » pour publier, et Forgejo aussi pour ouvrir.

### Ce qui peut vous nuire aujourd'hui

- [x] **P0-02 · Rien ne s'exécute dans un dossier non approuvé.** *Ce qui change* : la promesse du guide devient vraie partout. L'agent, Test Radar, Performance Observatory, Build Flow, les carnets de calcul, Game Studio et Model Studio refusent de lancer quoi que ce soit tant que vous n'avez pas fait confiance au dossier. Faire confiance à un dossier très large (votre dossier personnel, un disque) ne vaut plus pour chaque dépôt qu'il contient ; un projet en ligne demande toujours sa propre confiance. Enfin, l'agent demande avant d'écrire les fichiers de CI de Forgejo, de Gitea et des autres services, et plus seulement ceux de GitHub et GitLab. *Déjà là* : Git, les tâches, le débogueur et les serveurs de langage refusent déjà. *Fait quand* : un test ouvre un dossier piégé, essaie chaque chemin qui lance un programme, dont la porte commune vers le terminal, et ne trouve aucune trace d'exécution ; un autre approuve le dossier parent, y ouvre un autre dépôt et vérifie que rien ne s'exécute ; un troisième vérifie que l'agent demande pour chaque fichier de CI que Visual Pipeline sait lire ; un nouvel outil qui oublie la question fait échouer la CI ; le guide est corrigé. *Où on en est* (23/12/2026) : écrit et relu. L'agent ne lance plus rien dans un dossier non approuvé, ni après un changement de dossier. Un dossier qui regroupe des projets ne répond plus pour eux : chacun pose sa question une fois. L'agent demande avant de toucher aux fichiers de CI de vingt-six services et à ceux qu'ils appellent. Un test lit les sources et attrape l'outil qui oublie de demander. Les essais du moteur passent sous Linux, Windows et macOS ; ceux de la fenêtre passent sous Linux, et les autres systèmes les auront avec P0-12. *Taille* : moyenne.
- [x] **P0-03 · Vos secrets ne partent plus chez un modèle, par aucun chemin.** *Ce qui change* : la modification par l'IA, la complétion en ligne, le message de commit, la relecture par l'IA, l'explication du terminal, la traduction de code, Security Scanner, Database Studio et tous les autres outils qui posent une question au modèle masquent les mots de passe et les clés avant l'envoi. Aujourd'hui ils envoient le texte tel quel, et le fournisseur proposé par défaut est en ligne. Un fichier privé (`.env`, clé) demande votre accord. *Déjà là* : le masquage, utilisé par l'assistant, l'agent et la recherche par le sens. *Fait quand* : toutes les demandes passent par un seul endroit, un test met un faux secret dans chaque chemin et ne le retrouve dans aucun envoi, et le texte rendu par l'IA ne remplace jamais un vrai secret par des points. *Où on en est* (23/12/2026) : fait. Un secret que VYRON ne reconnaît pas part tel quel, et le guide le dit ; un agent externe lit lui-même sa copie du projet, hors de cette porte. *Taille* : moyenne.
- [x] **P0-04 · « Arrêter » arrête vraiment.** *Ce qui change* : sous Windows, arrêter une commande de l'agent arrête aussi ce qu'elle a lancé ; aujourd'hui l'agent peut rester bloqué. Les fenêtres noires qui risquent de clignoter à chaque commande n'apparaissent plus : l'arrêt lui-même, Test Radar, Performance Observatory et Code Playground sont corrigés de la même façon. *Déjà là* : la bonne façon d'arrêter existe dans `vyron-core`, l'agent ne s'en sert pas. *Fait quand* : le test qui lance un programme, puis un autre dedans, et les arrête tous les deux passe sous Windows, macOS et Linux ; ce point ajoute pour cela `vyron-core` et `vyron-agent` aux essais lancés sous Windows et macOS. Un autre test vérifie que chaque programme lancé sous Windows l'est sans fenêtre. *Où on en est* (23/12/2026) : fait ; les essais passent sous Linux, Windows et macOS, dans la CI. *Taille* : moyenne.
- [x] **P0-05 · Ce que l'agent change ou efface se retrouve.** *Ce qui change* : l'état d'avant de chaque fichier touché par l'agent est gardé sur le disque. Vous pouvez revenir en arrière même après avoir fermé VYRON. Aujourd'hui un fichier que Git ne connaît pas, effacé par l'agent, est perdu à la fermeture. *Déjà là* : le retour en arrière en mémoire, et l'historique local des fichiers enregistrés (Code Timeline). *Fait quand* : un test fait effacer un fichier par l'agent, relance VYRON et le retrouve intact. *Où on en est* (24/12/2026) : fait. L'essai qui efface, relance et retrouve passe sous Linux et Windows ; sous macOS, ceux qui gardent et remettent les copies. Pas couvert : ce qu'une commande change hors du projet ou dans les dossiers que VYRON ne copie pas (il les nomme), et ce qu'un agent externe écrit de lui-même dans le projet. *Taille* : petite.
- [x] **P0-06 · Un fichier d'état abîmé ne fait plus tout oublier.** *Ce qui change* : les dossiers récents, les onglets et la confiance accordée survivent à une coupure pendant l'écriture. Si le fichier est illisible, VYRON reprend la copie d'avant et vous le dit. *Déjà là* : l'écriture sûre, déjà employée pour vos documents. *Fait quand* : un test coupe l'écriture en deux et retrouve l'état précédent, avec un message. Avant de toucher au format, des exemples de tous les fichiers que VYRON écrit aujourd'hui (état, journal, santé, historique des tests, index) sont gardés dans les tests : P1-01 en aura besoin. Si un point précédent change déjà un de ces formats, il garde l'exemple lui-même. *Où on en est* (24/12/2026) : fait, vu sous Linux, Windows et macOS (39d6e0d). L'état coupé en deux revient, et VYRON le dit ; des réglages vidés aussi. Le fichier où la fenêtre garde sa place et sa taille (`app.ron`) n'est pas protégé : le perdre ne remet que la fenêtre à sa place de départ. *Taille* : petite.
- [x] **P0-07 · Une mise à jour ratée laisse l'ancien VYRON en place.** *Ce qui change* : sous Windows, si le nouveau programme ne peut pas prendre sa place, l'ancien revient. Aujourd'hui le raccourci pourrait ne plus rien ouvrir. *Déjà là* : la mise à jour signée et le renommage. *Fait quand* : un test sous Windows fait échouer la dernière étape, et VYRON démarre encore ; ce point ajoute pour cela `vyron-update` aux essais lancés sous Windows. *Où on en est* (23/12/2026) : fait ; l'essai qui fait échouer la dernière étape passe sous Linux et sous Windows, dans la CI. *Taille* : petite.
- [x] **P0-08 · Plus de valeur perdue ni de chiffre trompeur dans les vues.** *Ce qui change* : dans Database Studio, lancer un script n'abandonne plus sans rien dire les cellules modifiées, et un filtre fini par un commentaire ne cache plus la limite de la page. Performance Observatory n'affiche plus 0 comme une mesure. Decoder et Model Studio n'affichent plus une réponse périmée. Le comptage de Log Lens s'arrête à la demande. *Déjà là* : la liste écrite dans [défauts des vues](defauts-des-vues.md). *Fait quand* : chaque défaut est reproduit par un test, puis corrigé. La tâche rangée dans le mauvais projet est traitée en P1-03. *Où on en est* (23/12/2026) : fait, chaque défaut avec son test. La tâche rangée dans le mauvais projet est arrêtée avec son projet, pour Build Flow et Performance Observatory. *Taille* : moyenne.

### Les agents externes (D-01)

- [x] **P0-09 · Les garde-fous.** *Ce qui change* : VYRON répond aux demandes d'un agent externe en vous posant la question, et ne le lance jamais dans un dossier non approuvé. Un agent externe est un programme ordinaire : rien ne l'oblige à demander. Il travaille donc dans une copie, et une phrase dit avant le premier lancement ce qu'elle protège (votre projet) et ce qu'elle ne protège pas (le reste de votre ordinateur, jusqu'aux murs de P2-10 à P2-12). *Déjà là* : le dialogue (`vyron-acp`) et la copie du projet (`vyron-agent`). *Fait quand* : un faux agent qui demande à VYRON d'écrire, de lancer une commande ou de lire un fichier privé reçoit un refus sans votre accord ; un faux agent qui écrit sans demander ne touche que la copie, et votre projet reste intact. *Où on en est* (23/12/2026) : fait. La phrase d'avant le premier lancement est là, et VYRON demande de nouveau si l'agent change de programme ou d'arguments. *Taille* : moyenne.
- [x] **P0-10 · Le panneau.** *Ce qui change* : vous choisissez un agent, lui parlez dans le panneau de l'assistant, et relisez ses changements morceau par morceau. *Déjà là* : la relecture et le panneau de l'agent de VYRON. *Fait quand* : un parcours complet passe avec un faux agent, de la demande aux changements acceptés, y compris si l'agent plante au milieu. *Où on en est* (23/12/2026) : fait, avec un faux agent. Vous ajoutez un agent par un formulaire et vous le choisissez au-dessus de votre question. S'il plante, est arrêté, ou si vous fermez VYRON, votre projet ne contient que ce que vous avez accepté. Les vrais agents sont essayés en P0-11. *Taille* : moyenne.
- [ ] **P0-11 · Les réglages, le guide, et l'essai avec de vrais agents.** *Ce qui change* : vous ajoutez un agent déjà installé sans écrire de fichier. *Déjà là* : la fenêtre des préférences. *Fait quand* : au moins deux vrais agents, de deux fournisseurs différents, ont mené une tâche sur un projet d'essai ; ce qui n'a pas marché est corrigé ou écrit. Il faudra peut-être vos comptes chez eux. D-01 est alors coché. *Où on en est* : écrit et essayé avec un faux agent ; restent l'essai avec deux vrais agents, et Windows et macOS. *Taille* : petite.

### Les trois systèmes, à égalité

- [ ] **P0-12 · La suite de tests tourne aussi sous Windows et macOS.** *Ce qui change* : les fichiers, Git, le terminal et le reste y sont essayés, et plus seulement compilés. *Déjà là* : 1 587 fonctions de test, lancées sous Linux ; ailleurs, `vyron-acp` seule, puis les crates ajoutées par P0-04 et P0-07, que ce point étend à toutes les autres. *Fait quand* : la suite passe sur les trois systèmes, crate après crate ; chaque test laissé de côté a sa raison écrite, et la liste ne peut que raccourcir. *Où on en est* (26/12/2026) : sous Windows, les 36 crates passent toutes (`8f64dfb`). L'interface et Git y ont chacun leur tâche, et une fusion attend les trois. Sous macOS, l'interface (`vyron-ui`) attend encore dans une liste (`crates/vyron-core/tests/set_aside.toml`) ; la CI l'essaie aussi pour nommer ce qui échoue, sans retenir personne. *Taille* : moyenne, une étape par groupe de crates.
- [x] **P0-13 · Un défaut connu ne peut plus passer inaperçu.** *Ce qui change* : un changement cassé sous Windows n'arrive plus sur la branche principale. Si une machine macOS manque, l'état dit clairement « pas vérifié sur macOS ». Les failles publiées dans les bibliothèques sont cherchées chaque jour. *Déjà là* : `cargo deny`, la vérification des failles, à chaque envoi. *Fait quand* : un envoi d'essai cassé sous Windows est refusé ; un essai sans machine macOS affiche « pas vérifié » ; le contrôle quotidien a tourné une fois tout seul ; et une version ne peut pas être fabriquée sans la vérification des failles. *Où on en est* (26/12/2026) : fait, et les trois essais réels sont venus d'eux-mêmes. L'envoi `35af134` n'échouait que sous Windows parmi ce que la fusion attend : elle a été refusée. Pour `8798119`, sans machine, le commit dit « VYRON / macOS : pas vérifié ». La recherche des failles a tourné seule les 24, 25 et 26 décembre. Une version attend tous les contrôles, celui des failles compris. *Taille* : petite.

### La première version, prête à partir

- [x] **P0-14 · Chaque programme dit exactement qui il est, et le site dit vrai.** *Ce qui change* : la fenêtre « À propos » et les rapports de bogue donnent le commit et la date ; aujourd'hui tous les paquets d'essai s'appellent « 0.1.0 ». Le site cesse d'annoncer un index de recherche qui n'existe pas et d'anciennes phases. *Déjà là* : les pages en trois langues. *Fait quand* : deux paquets différents ne portent plus le même nom, et chaque phrase du site sur l'état de VYRON est vérifiée dans le code ; ce que P0-21 ajoutera au débogueur n'y est plus annoncé avant d'exister. *Où on en est* (23/12/2026) : écrit et relu. « À propos », le rapport de bogue et `vyron --version` donnent le commit et la date ; chaque paquet d'essai porte son commit dans son nom et remplace le précédent ; chaque phrase du site sur l'état de VYRON a été vérifiée dans le code. La CI fabrique les paquets de Windows et de Linux avec ces noms ; ceux de macOS suivent la même règle. *Taille* : petite.
- [x] **P0-15 · La répétition générale.** *Ce qui change* : quand vous déciderez de publier, le chemin aura déjà été parcouru. *Déjà là* : la préparation (`scripts/release.sh`), la fabrication des installateurs et la signature des mises à jour, jamais déclenchées par une vraie version. *Fait quand* : avec une clé d'essai et un faux site de téléchargement, une version A s'installe puis devient la version B sur les trois systèmes, sans rien publier ; les notes de version sont écrites et relues. **Publier reste votre geste.** *Où on en est* (23/12/2026) : fait. La CI joue la répétition sur les trois systèmes à chaque changement de ce chemin : programme seul partout, AppImage, .deb et .rpm sous Linux, .msi sous Windows, .dmg sous macOS. Les notes des trois langues ont été relues. *Taille* : moyenne.

### Ce qui peut suivre, sans retenir la sortie

La suite des projets en ligne, que vous avez demandée, puis le débogueur.

- [x] **P0-16 · Publier sur la branche en cours et reprendre ce que d'autres ont changé.** *Ce qui change* : si la branche a bougé sur le serveur, VYRON fait entrer ces changements, montre les conflits et n'écrase rien. *Déjà là* : P0-01 et l'éditeur de conflits. *Fait quand* : les tests couvrent des changements séparés, les mêmes lignes, une branche réécrite et une branche protégée ; votre travail est copié à part avant toute reprise. *Taille* : moyenne. *À traiter ici aussi* : quand la branche de départ a été réécrite sur le serveur, celui-ci peut refuser même une nouvelle branche, avec un message brut de Git. *Où on en est* (24/12/2026) : fait ; les essais passent sous Linux, Windows et macOS, avec un faux serveur. Les vrais sites sont essayés avec P0-01 et P0-17.
- [ ] **P0-17 · Choisir un projet dans la liste des vôtres.** *Ce qui change* : vous connectez un compte GitHub, GitLab ou Gitea et choisissez au lieu de taper une adresse. *Déjà là* : le trousseau du système et le client web unique. La crate `vyron-forge` naît ici : c'est son premier usage. *Fait quand* : une même série d'essais passe sur trois faux serveurs (refus, trop de demandes, plusieurs pages, renvoi vers une autre adresse) ; oublier un compte efface son jeton. *Où on en est* (23/12/2026) : `vyron-forge` est écrite et relue, et la même série d'essais passe sur trois faux serveurs. La fenêtre aussi est écrite et relue : connecter un compte, voir et chercher ses projets, en ouvrir un sans le cloner, oublier un compte et son jeton. Il reste à l'essayer à la main sur de vrais comptes GitHub, GitLab, Gitea et Forgejo, et avec les trousseaux de Windows, macOS et Linux. *Taille* : moyenne.
- [ ] **P0-18 · Retrouver et ranger ses projets en ligne.** *Ce qui change* : une fenêtre liste vos projets en ligne avec leur taille, les met à jour et les retire. Elle peut aussi récupérer l'historique complet quand vous le demandez, ce qui rend Hotspots, Knowledge Map et l'auteur de chaque ligne utilisables sur ces projets. *Déjà là* : les copies de P0-01, ouvertes sans leur historique. *Fait quand* : VYRON refuse de retirer un projet qui contient du travail non publié, y compris un document pas encore enregistré ; et après avoir récupéré l'historique d'un projet d'essai, Hotspots s'affiche. *Où on en est* (24/12/2026) : écrit, relu et essayé dans la vraie application sous Linux. Fichier › Mes projets en ligne… les liste, les met à jour, les retire et fait venir leur historique. Le moteur passe ses essais sur les trois systèmes. La mise d'un projet à la Corbeille passe sous Windows. Reste un historique à récupérer depuis un vrai site. *Taille* : petite.
- [ ] **P0-19 · Les très gros projets, et les très gros fichiers.** *Ce qui change* : on voit l'arborescence sans tout télécharger, on choisit ses dossiers, et l'on télécharge un fichier LFS quand on en a besoin. *Déjà là* : la technique a été essayée pendant l'étude, sauf pour LFS. *Fait quand* : une publication partielle ne perd aucun autre fichier, et un fichier non téléchargé n'est jamais montré comme vide. *Où on en est* (24/12/2026) : le moteur est écrit ; il ouvre, publie, reprend les changements et télécharge des dossiers sans perdre un fichier. La fenêtre pour choisir ses dossiers est écrite, relue et essayée dans la vraie application sous Linux : un fichier resté en ligne se voit, se télécharge, et n'est jamais montré vide ni remplacé. Les guides et le site le disent. Pour les gros fichiers LFS, le moteur est écrit et relu : il en télécharge un seul, à la demande, et vérifie ce qu'il a reçu. Leur page est dans la fenêtre : taille, progression, arrêt, et la raison quand un téléchargement échoue. Restent de vrais serveurs LFS, Windows et macOS. Publier un gros fichier modifié reste refusé. *Taille* : moyenne.
- [ ] **P0-20 · Bitbucket et Azure DevOps.** *Ce qui change* : les projets d'entreprise s'ouvrent comme les autres. *Déjà là* : la série d'essais de P0-17. *Fait quand* : elle passe pour ces sites, et une publication à la main réussit sur chacun. Il faudra vos comptes, ou des comptes d'essai ; sans eux, le point reste ouvert et le site concerné est marqué « non essayé ». *Où on en est* (24/12/2026) : les projets de Bitbucket et d'Azure DevOps, le site comme le serveur d'une entreprise, se listent, s'ouvrent et se publient, avec un faux serveur ; l'écran, le guide et le site disent que rien n'a été essayé avec un vrai compte. Reste cet essai. *Taille* : moyenne.
- [x] **P0-21 · Le débogueur tient ce que le site promet.** *Ce qui change* : il s'arrête quand le programme plante, utilise l'environnement Python du projet et accepte des arguments. *Déjà là* : l'affichage d'un arrêt sur erreur ; les carnets de calcul savent déjà trouver cet environnement. *Fait quand* : les vrais débogueurs de la CI s'arrêtent sur une erreur en Python et en C++, avec un argument donné ; `debugpy`, le débogueur de Python, est ajouté à la CI, qui n'essaie aujourd'hui que C et Rythme. *Où on en est* (23/12/2026) : écrit et relu. Le débogueur s'arrête là où le programme plante et dit pourquoi, prend l'environnement Python du projet une fois le dossier approuvé, et garde les arguments donnés. Essayé ici avec GDB 15, lldb-dap, debugpy et Rythme. La CI le vérifie avec les vrais débogueurs : 21 essais, dont C++ et Python arrêtés sur leur erreur. *Taille* : petite.

La création d'une demande de fusion depuis VYRON, dernière étape des projets en ligne, rejoint la revue de code (P5-06). **Le travail par SSH** (D-02 de la 3.0) est placé en fin de phase 1 : P1-11 et P1-12.

## Phase 1 : les fondations

Que les parties de VYRON se parlent par des contrats communs. Peu de choses se verront, mais chaque point corrige un défaut réel ou sert au suivant.

**Critère de sortie, le vôtre** : les domaines communiquent sans dépendances circulaires. C'est déjà vrai aujourd'hui ; on y ajoute donc une preuve : *changer de projet pendant une tâche ne range plus rien au mauvais endroit, et tout ce qui écrit un fichier passe par la même porte.* Le travail par SSH (P1-11 et P1-12) n'en fait pas partie : il termine la 3.0.

Un écart avec votre liste : le passage d'une version à l'autre de vos données vient en premier, car les points suivants changent ces fichiers.

- [ ] **P1-01 · Vos données suivent les nouvelles versions.** *Ce qui change* : mettre VYRON à jour ne perd ni état, ni journal, ni index ; une donnée écrite par une version plus récente est refusée avec une phrase claire, jamais effacée. *Déjà là* : un numéro de version dans la mémoire du projet et les mises à jour, pas ailleurs. *Fait quand* : des fichiers d'exemple écrits par la version d'aujourd'hui (gardés depuis P0-06) restent lisibles, y compris après chacun des points qui suivent. *Où on en est* (24/12/2026) : écrit et relu, essayé sous Linux. Dix sortes de fichiers, écrits par une version plus récente, passent deux visites entières sans changer d'un octet, et VYRON le dit. L'aller et retour avec une ancienne version ne perd rien et n'approuve aucun dossier. Restent Windows et macOS, dans la CI. À savoir : les commentaires écrits à la main dans `config.toml` se perdent encore quand un réglage change dans la fenêtre. *Taille* : moyenne.
- [ ] **P1-02 · Un projet a une identité.** *Ce qui change* : déplacer ou renommer un dossier ne fait plus perdre sa courbe de santé, l'historique de ses tests ni son index. *Déjà là* : ces fichiers, nommés d'après le chemin du dossier. La crate `vyron-platform-core` naît ici, avec `ProjectId` seulement ; un projet en ligne y est reconnu par son serveur, son dépôt et sa branche. *Fait quand* : un test déplace un projet et retrouve tout ; deux copies d'un même projet ne se mélangent pas ; les anciens fichiers sont repris. *Où on en est* (24/12/2026) : écrit et relu, avec [l'architecture de la plateforme](architecture/platform-architecture.md). Le registre des projets, la reprise des anciens fichiers et la question pour un projet cloné de nouveau sont essayés sous Linux ; reste macOS, dans la CI. Sous Windows, un dossier n'est reconnu que par sa date de création : si un dossier voisin créé au même instant est effacé, puis le projet renommé, VYRON peut le prendre pour un nouveau projet et ne plus montrer son historique, sans rien effacer. Lire le numéro du dossier l'éviterait ; c'est à vous de décider de cette dépendance. *Taille* : moyenne.
- [ ] **P1-03 · « Le projet a changé » : tout le monde l'apprend.** *Ce qui change* : le résultat d'un outil va toujours au projet pour lequel il a été lancé. C'est un défaut connu de Dependency Guardian, Build Flow et Performance Observatory. *Déjà là* : chaque outil garde sa propre copie du dossier ouvert. La crate `vyron-event-bus` naît ici, avec trois événements : projet ouvert, projet fermé, dossier approuvé. *Fait quand* : un test change de projet au milieu d'une tâche de chacun de ces outils ; le défaut est retiré de la liste. *Où on en est* (24/12/2026) : écrit, pour les 29 outils et les trois studios ; les règles sont dans [les événements de la plateforme](architecture/event-system.md). Reste à le voir passer sous Windows et macOS. *Taille* : moyenne.
- [ ] **P1-04 · « Un fichier a changé » : une seule porte pour écrire.** *Ce qui change* : ce que l'agent ou un outil a réécrit apparaît dans Code Timeline ; Git, l'aperçu et les réglages suivent aussitôt. *Déjà là* : l'écriture sûre des fichiers ; mais chaque partie qui écrit prévient les autres à la main, et les listes diffèrent. *Fait quand* : un test écrit par chaque chemin et vérifie que tous les intéressés l'ont su ; écrire dans le projet sans passer par la porte fait échouer la CI. *Où on en est* (26/12/2026) : première séance faite, essayée sous Linux. L'agent, les propositions acceptées, huit outils et deux studios passent par la porte. Aucun d'eux ne remplace un fichier en lecture seule. Restent l'explorateur, le remplacement dans le projet, les serveurs de langage, les liens Markdown, la mémoire du projet et les visites guidées : la CI les nomme un par un, et la liste ne peut que raccourcir. *Taille* : moyenne, en deux séances.
- [ ] **P1-05 · Un document et sa version ne se confondent plus.** *Ce qui change* : rien à l'écran. Une réponse arrivée en retard ne peut plus, par une erreur de programmation, être prise pour celle d'un autre fichier. Aucun cas réel n'a été trouvé : c'est une prévention, avant que davantage d'agents écrivent. *Déjà là* : deux nombres sans type, passés côte à côte. *Fait quand* : les inverser ne compile plus, et tous les tests passent inchangés. *Taille* : petite.
- [ ] **P1-06 · Une seule façon de lancer un programme, avec son résultat.** *Ce qui change* : une tâche dit si elle a réussi, en combien de temps et sur quel état du code ; aujourd'hui VYRON note seulement qu'elle a été lancée. Une seule file décide de ce qui tourne en même temps : c'est le planificateur (*Scheduler*) de votre document, à ses débuts. *Déjà là* : l'arrêt de P0-04 et les tâches de fond communes, réservées aux fenêtres. *Fait quand* : les tâches, Test Radar, Performance Observatory, Build Flow et l'agent passent par là, et une étape perdue finit en échec, jamais « en cours ». C'est la base des phases 2 et 3. *Taille* : moyenne.
- [ ] **P1-07 · Une seule règle pour les permissions.** *Ce qui change* : les mêmes mots partout (lire, écrire, supprimer, exécuter, envoyer à un modèle, aller sur le réseau, publier) et un seul endroit qui décide, pour l'agent de VYRON, les agents externes et les outils. *Déjà là* : trois vérifications séparées dans l'agent, quatre permissions pour les extensions, la confiance dans le dossier. *Fait quand* : un tableau de cas, le même pour tous, passe dans les tests ; aucun chemin ne décide seul. *Taille* : moyenne.
- [ ] **P1-08 · Le journal des décisions.** *Ce qui change* : vous pouvez relire ce que l'agent a fait, ce que vous avez accepté, et quand. *Déjà là* : Work Journal, qui ne note que vos propres actions. Ce sont les premiers événements conservés, avec leur identité complète, et le premier usage d'une base SQLite pour les données de VYRON ; vos réglages restent des fichiers lisibles. *Fait quand* : chaque accord et chaque action de l'agent y est ; une ligne modifiée après coup se voit ; les secrets y sont masqués ; une base abîmée est mise de côté et refaite sans perdre les réglages, avec un message. *Taille* : moyenne.
- [ ] **P1-09 · Les contrats et les menaces, tenus par des tests.** *Ce qui change* : rien à l'écran. Un contrat ne change plus sans changer de version ; le desktop ne pourra jamais dépendre d'un serveur ; chaque menace connue de VYRON désigne le test qui la bloque. *Déjà là* : le test des couches, et le contrat des extensions. *Fait quand* : modifier un contrat, relier `vyron-app` à un serveur ou retirer un de ces tests fait échouer la CI. Chaque contrat a sa page dans `docs/`, et un contrat public sans page fait échouer la CI aussi. *Taille* : petite.
- [ ] **P1-10 · Les objectifs de vitesse, mesurés.** *Ce qui change* : on sait si VYRON ralentit, et où. *Déjà là* : l'ouverture, la mémoire et le temps par image, refaits à chaque version, sans alerte. *Fait quand* : le délai d'une frappe, la palette, l'ouverture d'un petit projet, le graphe et la reprise d'une session ont leur P95 publié sur des projets d'essai définis ; un fort ralentissement alerte. Un relevé sur de vrais ordinateurs demandera les vôtres. *Taille* : moyenne.
- [ ] **P1-11 · Ouvrir un dossier d'une autre machine par SSH.** D'abord une étude courte, avec un essai réel : comment se connecter depuis Windows, macOS et Linux ; faut-il un petit programme sur la machine distante, ou suffit-il d'échanger des fichiers ; que se passe-t-il quand la connexion tombe. *Ce qui change* : vous ouvrez, modifiez et enregistrez des fichiers d'un serveur, l'interface restant ici. *Déjà là* : le mode Neovim atteint un serveur distant ; l'identité de projet et la porte unique (P1-02, P1-04), sans lesquelles il aurait fallu tout écrire deux fois. *Fait quand* : le parcours passe contre un vrai serveur SSH dans la CI, y compris quand la connexion tombe : rien n'est perdu. *Taille* : petite pour l'étude, qui dira celle du reste ; l'audit juge l'ensemble grand.
- [ ] **P1-12 · Terminal, recherche et Git sur cette machine.** *Ce qui change* : la première étape du travail à distance est utilisable au quotidien. *Déjà là* : P1-06 et P1-11. *Fait quand* : chacun des trois travaille là-bas, et rien ne s'y exécute avant votre accord. D-02 de la 3.0 est alors coché, et la 3.0 est terminée. Serveurs de langage et débogueur à distance viendront avec le serveur (phase 6). *Taille* : donnée par l'étude de P1-11.

**Où naît chaque contrat de votre document.** Aucun n'est créé d'avance : chacun arrive avec le premier point qui s'en sert.

| Contrat | Point |
|---|---|
| `ProjectId` | P1-02 |
| `PlatformEvent` (abonnement et diffusion compris) | P1-03 |
| `TaskId`, et l'annulation d'une tâche | P1-06 |
| `Permission`, `Capability` | P1-07 |
| Le numéro commun à une même action (corrélation), les événements conservés, de quoi les observer | P1-08 |
| `AgentId`, `SessionId` | P2-07 |
| Le rejeu contrôlé des événements | P3-03 |
| `ArtifactId` | P3-16 |
| `ExtensionId` | P4-02 ; une extension n'a aujourd'hui qu'un nom |
| `UserId`, `WorkspaceId` | Phase 5 : P5-01 et P5-03 |

## Phase 2 : l'IA nouvelle génération

**Critère de sortie, le vôtre** : un agent peut réaliser une tâche multi-fichiers dans un environnement isolé, produire des tests et démontrer le résultat.

Trois écarts avec votre liste. L'isolation, la preuve et la comparaison passent avant l'orchestrateur, car deux agents ne peuvent travailler ensemble sans risque que chacun chez soi. Les agents spécialisés aussi, car il lui faut des agents à qui distribuer le travail. Enfin, des points s'ajoutent : l'index (P2-03), et ceux qui construisent Project Universe (P2-05, P2-06 et P2-19).

### Le bon contexte

- [ ] **P2-01 · Le Context Builder, premiers usages.** *Ce qui change* : la modification par l'IA, le message de commit et la relecture reçoivent ce qui compte, et vous voyez ce qui part : chaque morceau, sa source, sa raison, sa taille. *Déjà là* : le passage unique de P0-03 et la mémoire choisie par pertinence ; sa place est dans `vyron-agent`. *Fait quand* : les tests vérifient les morceaux choisis pour des demandes types, sans doublon et dans la limite du modèle. *Taille* : moyenne.
- [ ] **P2-02 · Toutes les demandes à l'IA passent par lui.** *Ce qui change* : même qualité et même transparence pour l'assistant, l'agent, la complétion et les outils. *Déjà là* : au moins six assemblages faits à la main. *Fait quand* : il n'en reste aucun, et l'ancien et le nouveau contexte sont comparés sur les mêmes demandes ; la même demande sur le même projet donne le même contexte ; un fichier ou une ligne cités dans une réponse et qui n'existent pas sont signalés. *Taille* : moyenne.
- [ ] **P2-03 · L'index du projet, pour le texte et pour le sens.** *Ce qui change* : la recherche ne relit plus tous les fichiers à chaque fois, et la recherche par le sens lit un grand projet en entier. *Déjà là* : la recherche par le sens s'arrête aux 4 000 premiers extraits ; il n'y a pas d'index du texte. *Fait quand* : un fichier modifié est retrouvé aussitôt, un index abîmé se refait seul, et le délai est mesuré face à votre objectif (P95 sous 250 ms). *Taille* : moyenne.

### Le graphe de contexte

- [ ] **P2-04 · Les fonctions et les tests entrent dans le graphe.** *Ce qui change* : VYRON sait quelle fonction en utilise une autre et quel test l'essaie. *Déjà là* : les fichiers et leurs imports, les définitions, les réponses des serveurs de langage, jamais réunis. *Fait quand* : sur des projets d'essai en plusieurs langages, les liens attendus sont trouvés ; un lien incertain est marqué comme tel. *Taille* : moyenne.
- [ ] **P2-05 · « Si je modifie cette fonction, qu'est-ce qui risque de casser ? »** *Ce qui change* : la réponse s'affiche avant de modifier, même sans IA : ce qui l'utilise, les tests concernés, les risques. *Déjà là* : P2-04 et « Comprendre ce changement », qui répond après coup. *Fait quand* : sur un projet d'essai, casser la fonction fait échouer des tests annoncés par la réponse. *Taille* : moyenne.
- [ ] **P2-06 · La fiche d'un élément, premier pas de Project Universe.** *Ce qui change* : cliquer sur un fichier ou une fonction du graphe donne son code, son histoire, ses tests et ses dépendances. *Déjà là* : tout est calculé, dans des fenêtres différentes. *Fait quand* : la fiche s'ouvre d'un clic, pour les quatre, sur un grand projet, dans le délai visé. *Taille* : moyenne.

### L'autonomie, sous contrôle

- [ ] **P2-07 · Une mission écrite, qui survit à la fermeture.** *Ce qui change* : objectif, niveau, budgets, outils et limite de modifications sont affichés avant de commencer. Conversations et missions se retrouvent après un redémarrage. *Déjà là* : une tâche en mémoire, avec un nombre d'étapes maximal. *Fait quand* : VYRON tué au milieu d'une mission la propose à la reprise ; un budget atteint l'arrête et vous demande ; annuler une mission arrête tout ce qu'elle a lancé. *Taille* : moyenne.
- [ ] **P2-08 · Les niveaux 1 à 3, tenus par les outils.** *Ce qui change* : au niveau 1, l'agent ne peut pas écrire, au lieu d'être prié de ne pas le faire ; au niveau 3, vous désignez les dossiers autorisés. *Déjà là* : le niveau 2 (« Relire d'abord ») et la règle unique de P1-07. *Fait quand* : un faux modèle qui essaie tout est arrêté à chaque niveau, et un test prouve que monter de niveau n'ajoute aucune permission. *Taille* : moyenne.
- [ ] **P2-09 · Une mission travaille dans une copie.** *Ce qui change* : l'agent modifie et teste à côté ; votre projet ne bouge qu'à votre accord. *Déjà là* : la copie et sa comparaison, faites pour D-01. *Fait quand* : une tâche sur plusieurs fichiers est menée dans la copie, dépendances installées et tests lancés, sans un octet changé dans le projet. Chaque commande demande encore votre accord. *Taille* : moyenne.
- [ ] **P2-10 · Un vrai mur, sous Linux.** *Ce qui change* : une commande de l'agent ne peut plus lire votre dossier personnel ni aller sur le réseau sans permission. *Déjà là* : la copie, qui n'est pas un mur ; les extensions ont le leur. *Fait quand* : un programme hostile échoue à lire une clé, à sortir de la copie et à joindre un serveur. Alors seulement, le niveau 4 s'ouvre sur ce système. *Taille* : moyenne.
- [ ] **P2-11 · Le même mur, sous macOS.** *Ce qui change* : le niveau 4 s'y ouvre. *Déjà là* : les essais de P2-10. *Fait quand* : les mêmes essais passent ; ce que le système ne permet pas est écrit. *Taille* : moyenne.
- [ ] **P2-12 · Le même mur, sous Windows.** *Ce qui change* : le niveau 4 s'y ouvre. *Déjà là* : les essais de P2-10. *Fait quand* : comme P2-11. *Taille* : moyenne.

### La preuve, puis plusieurs agents

- [ ] **P2-13 · « Terminé » veut dire prouvé.** *Ce qui change* : le rapport final montre les tests avant et après, les secrets cherchés, les fichiers sensibles touchés et ce qui n'a pas pu être vérifié. *Déjà là* : la preuve par les tests et « Comprendre ce changement », séparés. *Fait quand* : une mission sans test lancé ne peut pas s'annoncer réussie. Ce point atteint votre critère de sortie. *Taille* : moyenne.
- [ ] **P2-14 · Comparer deux solutions.** *Ce qui change* : deux essais d'une même mission, côte à côte : changements, tests, santé, coût. *Déjà là* : la comparaison des réponses de plusieurs modèles. *Fait quand* : le parcours passe avec deux faux agents dont l'un casse un test, et on voit lequel. *Taille* : petite.
- [ ] **P2-15 · Deux premiers agents spécialisés : Review et Test.** *Ce qui change* : le premier ne peut que lire, le second n'écrit que des tests. *Déjà là* : P2-08 ; un rôle est une description, pas un nouveau programme. *Fait quand* : chacun échoue à sortir de son rôle et rend la preuve attendue de lui. *Taille* : petite.
- [ ] **P2-16 · Architect, Developer, Debug, Security.** *Ce qui change* : quatre rôles de plus, chacun avec ses outils et sa preuve. *Déjà là* : l'analyse d'architecture, le débogueur et le scanner de sécurité. *Fait quand* : chacun réussit une tâche d'essai mieux que l'agent général, ou n'est pas gardé tel quel. *Taille* : moyenne.
- [ ] **P2-17 · Performance, Documentation, Release.** *Ce qui change* : les neuf rôles existent. Release prépare, et ne publie jamais. *Déjà là* : les mesures et les notes de version. *Fait quand* : comme P2-16. *Taille* : moyenne.
- [ ] **P2-18 · L'orchestrateur.** *Ce qui change* : une liste dit qui travaille, qui attend et ce qui est prêt à relire ; plusieurs agents avancent sans se marcher dessus. *Déjà là* : les missions, les copies et les espaces de travail parallèles de Git. *Fait quand* : deux missions qui veulent le même fichier passent l'une après l'autre, la panne de l'une n'arrête pas l'autre, et aucune n'est finie sans preuve. *Taille* : moyenne.
- [ ] **P2-19 · Project Universe : sécurité, agents, et vos questions.** *Ce qui change* : le graphe montre aussi les problèmes de sécurité et les agents au travail ; vous posez une question à l'IA sur ce que vous regardez. *Déjà là* : la fiche de P2-06, Security Scanner et la liste des missions de P2-18. *Fait quand* : sur un projet d'essai, une faille et un agent au travail se voient au bon endroit, et la réponse de l'IA cite les éléments du graphe dont elle parle. *Taille* : moyenne.

## Phase 3 : la plateforme d'ingénierie

**Critère de sortie, le vôtre** : un projet peut être construit, testé, analysé et livré par un workflow reproductible. *Le premier projet à le prouver sera VYRON lui-même.* « Livré » veut dire ici : un fichier vérifié, prêt à partir. La publication vient en phase 8, et les machines distantes en phase 6.

Des écarts avec votre liste. Workflow Studio, votre deuxième point, vient presque à la fin : il dessine un moteur qui doit d'abord exister. Test Center passe avant Build Center, parce qu'il part de plus d'existant. Trois points s'ajoutent : les constructions isolées (P3-07), qui sont dans vos exigences de sécurité ; le débogage de JavaScript, TypeScript et Go (P3-13), proposé par l'audit ; Project Universe (P3-21). Pour les pipelines distants, P3-20 suit et relance seulement ceux des sites Git : lancer un workflow de VYRON sur une autre machine attend P6-07.

### Les workflows

- [ ] **P3-01 · Un enchaînement décrit dans un fichier.** *Ce qui change* : un geste lance format, analyse, recherche de secrets, tests et construction, et s'arrête au premier échec. *Déjà là* : les tâches de `.vyron/tasks.toml`, que le workflow appelle sans les remplacer, et le lancement unique de P1-06. La crate `vyron-workflow` naît ici. *Fait quand* : VYRON se construit lui-même ainsi ; un fichier faux ou qui tourne en rond est refusé avant de commencer, avec la ligne en cause. *Taille* : moyenne.
- [ ] **P3-02 · Conditions, étapes en parallèle, nouvelles tentatives, délais, annulation.** *Ce qui change* : un enchaînement réaliste va plus vite et s'arrête proprement. *Déjà là* : P3-01. *Fait quand* : des tests couvrent l'échec d'une branche, l'annulation en plein parallèle et le délai dépassé ; aucun programme ne survit. *Taille* : moyenne.
- [ ] **P3-03 · Reprendre après une interruption, et garder l'historique.** *Ce qui change* : VYRON fermé au milieu, le workflow reprend à l'étape interrompue ; chaque exécution passée garde son résultat. *Déjà là* : la base locale de P1-08. *Fait quand* : VYRON tué à chaque étape, la reprise donne le même résultat qu'une exécution d'une traite. *Taille* : moyenne.
- [ ] **P3-04 · Les secrets et l'étape d'accord.** *Ce qui change* : une étape reçoit une clé du trousseau sans qu'elle soit écrite nulle part ; une étape sensible attend votre accord. *Déjà là* : le trousseau, le masquage et la règle de P1-07. *Fait quand* : la clé n'apparaît dans aucun journal, et un agent ne peut ni donner l'accord ni modifier en silence un workflow de sécurité. *Taille* : petite.
- [ ] **P3-05 · Le départ automatique.** *Ce qui change* : à l'enregistrement, au commit ou à la main. *Déjà là* : les événements de P1-04. *Fait quand* : un dossier non approuvé ne déclenche rien, et un workflow ne peut pas se relancer sans fin. *Taille* : petite.
- [ ] **P3-06 · Ne pas refaire ce qui n'a pas changé.** *Ce qui change* : une étape dont rien n'a bougé est passée, et l'écran le dit. *Déjà là* : ce que font Cargo, npm ou Go, chacun pour soi. *Fait quand* : changer un seul fichier relance les bonnes étapes et elles seules ; en cas de doute, l'étape est refaite. *Taille* : moyenne.
- [ ] **P3-07 · Construire à l'abri.** *Ce qui change* : un workflow peut construire dans un environnement isolé, qui ne voit que le projet et ce que vous autorisez. *Déjà là* : les murs de P2-10 à P2-12. *Fait quand* : une construction piégée échoue à lire une clé et à écrire hors de sa place, sur les trois systèmes, et VYRON se construit ainsi. *Taille* : moyenne.

### Construire, tester, comprendre un échec

- [ ] **P3-08 · Reconnaître de quoi un projet est fait.** *Ce qui change* : VYRON propose construction, tests et lancement pour plus de langages, et dans les sous-projets. *Déjà là* : deux détections séparées, limitées à la racine du dossier. *Fait quand* : il n'y en a plus qu'une, essayée sur un projet type par langage. *Taille* : moyenne.
- [ ] **P3-09 · Les outils installés, et ceux qui manquent.** *Ce qui change* : avant de construire, VYRON dit quelle version de Rust, Node, Python ou Go le projet demande et laquelle est là ; le profil Debug ou Release est choisi une fois. *Déjà là* : l'installation proposée des serveurs de langage. *Fait quand* : un projet qui demande une version absente l'annonce avant l'échec ; rien ne s'installe sans votre accord. *Taille* : moyenne.
- [ ] **P3-10 · Test Center : le bon test, tout de suite.** *Ce qui change* : lancer un seul test depuis sa ligne, ou seulement ceux qui ont échoué ; lire les rapports standard de n'importe quel outil. *Déjà là* : Test Radar, avec son historique. *Fait quand* : le parcours passe pour chaque outil déjà connu. *Taille* : moyenne.
- [ ] **P3-11 · Ce que les tests essaient vraiment.** *Ce qui change* : une couleur en marge montre les lignes essayées, aussi dans « Comprendre ce changement » ; les tests de bout en bout gardent leurs captures d'écran. *Déjà là* : la liste des tests d'un fichier. *Fait quand* : sur un projet d'essai, une ligne jamais essayée est signalée. *Taille* : moyenne.
- [ ] **P3-12 · Build Center.** *Ce qui change* : un écran pour tous les langages : erreurs cliquables, durée, comparaison avec la construction d'avant. *Déjà là* : Build Flow, pour Rust, dernière construction seulement. *Fait quand* : une erreur mène à sa ligne dans trois langages au moins, et l'historique survit à un redémarrage. *Taille* : moyenne.
- [ ] **P3-13 · Déboguer aussi JavaScript, TypeScript et Go.** *Ce qui change* : F5 marche pour eux ; un point d'arrêt peut avoir une condition ; on se branche sur un programme déjà lancé. *Déjà là* : Rust, C, C++, Python et Rythme ; Go depuis le 24/12/2026, à votre demande : F5 lance un programme ou les tests de son paquet avec Delve, et la CI l'essaie avec le vrai Delve. *Reste* : JavaScript, TypeScript, les conditions, se brancher sur un programme déjà lancé. *Fait quand* : les vrais débogueurs passent dans la CI. *Taille* : moyenne.

### Mesurer, garder, montrer

- [ ] **P3-14 · Un ralentissement se voit.** *Ce qui change* : les mesures sont gardées avec l'état du code, et VYRON signale ce qui a ralenti. *Déjà là* : Performance Observatory, qui oublie tout à la fermeture. *Fait quand* : un ralentissement mis exprès est trouvé, et le bruit ordinaire n'alerte pas. *Taille* : moyenne.
- [ ] **P3-15 · Quelle fonction coûte du temps, ou de la mémoire.** *Ce qui change* : un graphique montre où passe le temps, puis où part la mémoire, et mène à la ligne ; Rust d'abord, avec un outil externe reconnu. *Déjà là* : la mesure d'un programme entier. *Fait quand* : dans un programme d'essai, la fonction lente est désignée, et celle qui garde trop de mémoire aussi. *Taille* : moyenne, le temps d'abord, la mémoire ensuite.
- [ ] **P3-16 · Les fichiers produits, gardés et reconnus.** *Ce qui change* : ce qu'un workflow fabrique est rangé, comparé d'une version à l'autre et nettoyé. *Déjà là* : le calcul d'empreintes, pour les mises à jour. La crate `vyron-artifacts` naît ici. *Fait quand* : un fichier modifié est refusé, et le nettoyage ne touche jamais une version gardée. *Taille* : moyenne.
- [ ] **P3-17 · D'où vient ce fichier.** *Ce qui change* : chaque artefact dit son commit, ses commandes, ses outils et si le dossier avait des changements non enregistrés. *Déjà là* : P3-03 et P3-16. *Fait quand* : refaire l'artefact depuis sa fiche donne le même, ou dit ce qui diffère. *Taille* : petite.
- [ ] **P3-18 · Workflow Studio : voir.** *Ce qui change* : le workflow se dessine et avance sous vos yeux. *Déjà là* : le dessin de Visual Pipeline. *Fait quand* : chaque état, échec et attente d'accord compris, est lisible. *Taille* : petite.
- [ ] **P3-19 · Workflow Studio : modifier.** *Ce qui change* : ajouter, relier et régler une étape sans écrire le fichier. *Déjà là* : P3-18. *Fait quand* : modifier au dessin puis à la main ne perd ni commentaire ni étape. *Taille* : moyenne.
- [ ] **P3-20 · Suivre et relancer les pipelines distants.** *Ce qui change* : l'état et les journaux des exécutions de GitHub, GitLab et Gitea se lisent dans VYRON, avec le compte de P0-17. C'est le premier **connecteur** : une façon commune de relier un workflow à un service extérieur, que les extensions pourront reprendre en P4-02. *Déjà là* : la dernière exécution, sur GitHub seulement. *Fait quand* : une même série d'essais passe pour les trois ; relancer demande votre accord. *Taille* : moyenne.
- [ ] **P3-21 · Project Universe : vitesse, workflows et artefacts.** *Ce qui change* : le graphe montre les points lents, quel workflow essaie ou construit un élément, et quel fichier en sort. *Déjà là* : P2-19, les mesures de P3-15, l'historique de P3-03 et l'origine des fichiers de P3-17. *Fait quand* : dans le projet VYRON, on va d'une crate au workflow qui la construit, puis à l'installateur produit ; et une fonction lente s'y voit. *Taille* : petite.

## Phases 4 à 9

Vos points et vos critères, tels quels ; P4-09, P8-03 et P9-02 y ajoutent ce que votre document demande ailleurs, P4-10 et P4-11 ce que permettent vos choix de Go et de Rythme. Chaque phase sera découpée comme les précédentes quand son tour viendra, d'après le code de ce jour-là.

### Phase 4 : l'écosystème d'extensions

**Critère de sortie** : un développeur externe peut créer, tester, signer et distribuer une extension.

| Code | Point | Déjà là |
|---|---|---|
| P4-01 | SDK officiel | Fait et documenté, mais ni publié ni utilisable par d'autres, licence comprise |
| P4-02 | API publique versionnée | API 1.1 ; restent les événements, l'interface, le stockage isolé et les workflows, connecteurs compris |
| P4-03 | Catalogue d'extensions | Signé, pour vos extensions seulement |
| P4-04 | Signature | Celle du catalogue ; pas celle de chaque auteur |
| P4-05 | Permissions | Quatre, tenues par le bac à sable |
| P4-06 | Mise à jour | Proposée quand on regarde le catalogue |
| P4-07 | Gestion des incompatibilités | Fait pour l'API 1.0 |
| P4-08 | Documentation pour développeurs tiers | Un guide ; pas de tutoriel complet |
| P4-09 | Dépendances vérifiées entre extensions, et vos trois catégories (UI, Engine, Platform) ; demandées dans votre partie 6.6 | Rien |
| P4-10 | Écrire une extension en Go | Rust seulement. Mesuré le 24/12/2026 : un module construit par Go 1.27.5 pour WebAssembly (`GOOS=wasip1`, 1,9 Mo) est refusé tel quel par le bac à sable. Il demande dix fonctions du système (horloge, hasard, sortie…) que VYRON ne donne pas, et veut être initialisé avant sa première commande |
| P4-11 | Écrire une extension en Rythme, à votre demande du 24/12/2026 | Écrit : un `main.ry` et rien à construire, avec les limites et les permissions des autres extensions ; « Listes », livrée avec VYRON, est écrite ainsi. Restent : la voir passer sous Windows et macOS, la publier dans le catalogue en ligne (il faut votre signature), et traduire en espagnol les erreurs du langage |

### Phase 5 : la collaboration

**Critère de sortie** : plusieurs utilisateurs peuvent collaborer sur un projet avec des permissions vérifiables.

Comptes, présence et synchronisation ont besoin d'un serveur, qui n'arrive qu'en phase 6. La proposition est de commencer par ce qui passe par Git et les sites Git (votre décision 11) ; avec elle, la phase 5 ne se termine qu'avec la phase 6.

Quand cette phase sera découpée, vos sept essais y auront chacun leur point : conflits de synchronisation, déconnexion, reconnexion, permissions retirées, accès simultanés, cohérence des événements, isolation entre équipes.

| Code | Point | Déjà là |
|---|---|---|
| P5-01 | Identity Engine | Rien |
| P5-02 | Comptes et équipes | Les comptes des sites Git (P0-17) |
| P5-03 | Workspace partagé | Mémoire, règles et tâches du projet, partagées par Git |
| P5-04 | Synchronisation | Rien |
| P5-05 | Commentaires | Notes épinglées aux lignes ; pas de réponses |
| P5-06 | Revue de code, demandes de fusion comprises | « Comprendre ce changement » |
| P5-07 | Présence | Rien |
| P5-08 | Notifications | Dans la fenêtre seulement |
| P5-09 | Historique partagé | Les décisions du projet |

### Phase 6 : le serveur

**Critère de sortie** : déployer et administrer une instance indépendante de VYRON.

| Code | Point | Déjà là |
|---|---|---|
| P6-01 | Serveur auto-hébergeable, en Rust ou en Go : à choisir avec le premier usage réel | Des services qui ne dépendent pas de l'interface |
| P6-02 | API REST | Les contrats de la phase 1 |
| P6-03 | WebSocket (événements en direct) | Rien |
| P6-04 | Authentification | Rien |
| P6-05 | Gestion des équipes | Rien |
| P6-06 | Gestion des sessions | Rien ; la suite du travail à distance (P1-12) trouvera sa place ici |
| P6-07 | Workers (exécuteurs distants), en Rust ou en Go comme le serveur | Le moteur de la phase 3 |
| P6-08 | Stockage des artefacts | Celui de P3-16 |
| P6-09 | Administration | Rien |

### Phase 7 : le web et le mobile

**Critère de sortie** : toutes les actions prises en charge respectent les mêmes permissions et contrats.

| Code | Point | Déjà là |
|---|---|---|
| P7-01 | Web Console | Rien |
| P7-02 | Application iOS | Rien |
| P7-03 | Application Android | Rien |
| P7-04 | Notifications | P5-08 |
| P7-05 | Validation des agents | Les accords, sur le desktop |
| P7-06 | Gestion des tâches | Rien |
| P7-07 | Suivi des pipelines | P3-20, sur le desktop |
| P7-08 | Revue des modifications | P5-06, sur le desktop |

### Phase 8 : la livraison

**Critère de sortie** : un projet peut suivre un parcours complet de développement à livraison.

| Code | Point | Déjà là |
|---|---|---|
| P8-01 | Gestion des releases | Numéro et notes proposés |
| P8-02 | Signatures des artefacts | Pour les mises à jour de VYRON seulement |
| P8-03 | SBOM (liste des composants), avec les licences | Export limité aux dépendances déclarées ; les licences ne sont pas lues |
| P8-04 | Provenance | P3-17 ; restera à la signer |
| P8-05 | Publication | Rien ; toujours avec votre accord |
| P8-06 | Déploiements | Rien |
| P8-07 | Rollback (retour en arrière) | Rien ; quand la cible le permet |
| P8-08 | Intégrations facultatives | Rien ; jamais une dépendance |

### Phase 9 : la plateforme complète

**Critère de sortie** : la plateforme est stable, extensible, documentée et exploitable en production.

| Code | Point | Déjà là |
|---|---|---|
| P9-01 | Multi-agents avancés | L'orchestrateur de P2-18 |
| P9-02 | Intelligence architecturale : comparer plusieurs architectures, proposer des refactorisations, suivre les flux de données | Imports en cercle, points chauds |
| P9-03 | Analyse prédictive | La note qu'aurait le projet après un changement |
| P9-04 | Workflows intelligents | Le moteur de la phase 3 |
| P9-05 | Automatisation personnalisable | Macros, tâches, commandes d'extensions |
| P9-06 | Écosystème communautaire | Le catalogue de la phase 4 |
| P9-07 | Extensions avancées | L'API de la phase 4 |
| P9-08 | Optimisation globale | Les mesures de P1-10 |

## Ce que vos phases ne plaçaient pas

Votre document demande ces choses sans les mettre dans une phase. Voici où elles ont été rangées ; si l'une vous semble oubliée ou mal placée, dites-le.

| Demandé | Où |
|---|---|
| Planificateur de la plateforme (*Scheduler*) | P1-06, puis P3-02 |
| *Observability* : métriques, traces, journaux | P1-08 et P1-10, puis la phase 6 |
| Constructions isolées | P3-07 |
| Mesure de la mémoire, fonction par fonction | P3-15 |
| Connecteurs de workflows | P3-20, ouverts aux extensions en P4-02 |
| Dépendances et catégories d'extensions | P4-09 |
| Licences des dépendances | P8-03 |
| Comparaison d'architectures, suggestions de refactorisation | P9-02 |

### Project Universe, étape par étape

Votre fonctionnalité phare n'a pas de phase dans votre document. Elle avance donc avec ce dont elle a besoin :

| Ce qu'on y voit | Où |
|---|---|
| Fichiers et imports | Déjà là : Project Graph |
| Fonctions et tests | P2-04 |
| « Si je modifie cette fonction, qu'est-ce qui risque de casser ? » | P2-05 |
| Code, histoire, tests et dépendances d'un élément, d'un clic | P2-06 |
| Sécurité, agents au travail, questions à l'IA | P2-19 |
| Performances, workflows et artefacts | P3-21, car il faut d'abord savoir quelle fonction coûte (P3-15) |
| Flux de données | P9-02 |

### Vos documents, écrits avec le travail qu'ils décrivent

Aucun n'est écrit d'avance. Les feuilles de route restent dans `docs/`, à côté de celles de la 2.0 et de la 3.0, au lieu d'un dossier `docs/roadmap/` : les pages d'accueil du dépôt (README) et l'audit mènent déjà à cet endroit. La vision s'appelle `vision-plateforme.md` et non `vision-3.0.md`, puisque la 3.0 est déjà une autre feuille de route.

| Dossier | Document et point qui l'écrit |
|---|---|
| `architecture/` | `platform-architecture.md` : P1-02 · `event-system.md` : P1-03 · `storage-architecture.md` : P1-08 · `api-contracts.md` : P1-09 · `crate-architecture.md` et `dependency-rules.md` : existent déjà sous le nom `docs/architecture-cible.md`, qu'un test relit à chaque envoi |
| `ai/` | `permissions.md` : P1-07 · `ai-architecture.md` et `context-engine.md` : P2-02 · `autonomy-levels.md` : P2-08 · `multi-agent-system.md` : P2-18 |
| `platform/` | `workflow-engine.md` : P3-01 · `artifacts.md` : P3-16 · `extension-platform.md` : P4-02 · `identity.md` et `collaboration.md` : phase 5 · `server.md` : P6-01 |
| `security/` | `threat-model.md` et `security-requirements.md` : P1-09 · `sandboxing.md` : P2-10 |
| `quality/` | `test-strategy.md` : P0-12 · `release-criteria.md` : P0-15 · `performance-targets.md` : P1-10 |

## Vu par l'audit du 23/12/2026, hors de votre document

Les principaux travaux vus par l'audit et qui n'ont pas de point ci-dessus. Ils attendent, avec une place conseillée.

| Travail | Place conseillée |
|---|---|
| Installer un agent externe d'un clic, depuis la liste publique | Après P0-11 |
| Laisser les agents se servir de vos serveurs MCP | Après P1-07 |
| Prêter la compréhension du projet (santé, tests, mémoire) aux agents externes | Après P2-02 |
| Rendre le texte de l'éditeur lisible par les lecteurs d'écran ; montrer où est le clavier | Pendant la phase 1 |
| Cloner, fusionner et supprimer une branche sans ligne de commande | Après P0-18, sur la reprise des changements de P0-16 |
| Ouvrir un projet dans son conteneur de développement (un environnement tout prêt, décrit par le projet) | Après P1-12, sur la même base |
| Confirmer une suppression définitive là où il n'y a pas de Corbeille ; suivre le thème clair ou sombre du système ; réduire les animations ; mots mal coloriés dans quelques langages ; symbole courant qui manque parfois dans le fil d'Ariane | Petites séances, au fil de l'eau |
| Davantage de tests pour le terminal, Neovim et Markdown | Avec P0-12 |

## Décisions qui n'appartiennent qu'à vous

Répondez quand vous voulez, par le numéro. **« 3 oui » veut dire : je prends la réponse conseillée** ; sinon, dites-le avec vos mots. En attendant, le travail continue comme indiqué. Elles sont dans l'ordre où elles serviront.

**1. L'agent peut-il effacer un fichier ordinaire sans demander, s'il est toujours récupérable ?**
- *Tranché le 23/12/2026* : oui, quand c'est utile à la tâche ; il demande quand la copie est impossible (P0-05).

**2. Après les défauts : les agents externes d'abord, ou la suite des projets en ligne d'abord ?**
- *Tranché le 23/12/2026* : les deux, en même temps.

**3. Qui a le droit d'utiliser VYRON ?** La licence actuelle n'autorise que l'évaluation privée, alors que le site invite à télécharger.
- Conseillé : usage gratuit de VYRON Desktop, code non réutilisable. À faire relire si l'enjeu est commercial.
- En attendant : la licence reste telle quelle.
- À trancher avant : la première version.

**4. Publiez-vous une première version, marquée « préversion » ?** Il faut d'abord ranger la clé de signature dans GitHub.
- Conseillé : oui, dès P0-15 coché.
- En attendant : tout est préparé, rien n'est publié.
- À trancher avant : la fin de la phase 0.

**5. Faire signer les installateurs par Apple et Microsoft ?** Vous l'aviez écarté ; votre document le demande. Cela suppose des comptes payants à votre nom.
- Conseillé : pas pour la préversion ; oui avant une version stable.
- En attendant : le guide explique l'avertissement à la première ouverture.
- À trancher avant : la première version stable.

**6. Votre document dit « journal immuable ». Acceptez-vous un journal où toute modification se voit, et que vous pouvez effacer en entier ?** Sur votre propre ordinateur, on peut garantir qu'une modification se voit, pas qu'elle soit impossible.
- Conseillé : oui ; il est gardé sans limite, vous seul l'effacez, en entier, et l'effacement s'y inscrit.
- En attendant : rien n'est gardé.
- À trancher avant : P1-08.

**7. Le travail par SSH : en fin de phase 1, ou après la phase 2 ?** En fin de phase 1, l'IA attend deux points de plus. Après la phase 2, l'IA avance plus tôt, mais la 3.0 reste ouverte plus longtemps.
- Conseillé : en fin de phase 1. Plus tôt, il faudrait l'écrire deux fois.
- En attendant : il reste ouvert dans la 3.0.
- À trancher avant : P1-11.

**8. Que fait une mission quand son budget est atteint ?**
- Conseillé : elle s'arrête et vous demande.
- En attendant : l'agent garde sa limite d'étapes.
- À trancher avant : P2-07.

**9. Le niveau 4 (l'agent travaille seul) doit-il attendre un vrai mur autour de lui ?**
- Conseillé : oui, système par système.
- En attendant : chaque commande demande votre accord.
- À trancher avant : P2-10.

### Plus tard, sans urgence

**10. Qui peut publier une extension dans le catalogue ?**
- Conseillé : au début, seulement ce que vous avez relu.
- À trancher avant : la phase 4.

**11. La phase 5 commence-t-elle par ce qui passe par Git, les comptes venant avec le serveur ?** Votre ordre met les comptes d'abord ; ils ont besoin du serveur de la phase 6.
- Conseillé : oui. La phase 5 ne se termine alors qu'avec la phase 6.
- À trancher avant : la phase 5.

**12. Le serveur : que chacun héberge le sien, ou proposer aussi un service que vous payez et surveillez ?**
- Conseillé : que chacun héberge le sien d'abord.
- À trancher avant : la phase 6.

**13. Sur téléphone, une page web avant de vraies applications ?** Les applications demandent un peu de Swift et de Kotlin, alors que l'application est en Rust.
- Conseillé : oui.
- À trancher avant : la phase 7.

## Journal

| Date | Point | Avant | Après | Commit |
|---|---|---|---|---|
| 23/12/2026 | P0-01, étape 1 | Il fallait cloner un projet pour y travailler. | Un projet s'ouvre par son adresse, se modifie et se publie sur une branche, après relecture. Essayé pour ouvrir : un projet de GitHub, un de GitLab, un de Gitea (34, 55 et 4 Mo sur l'ordinateur). Publier : avec un faux serveur seulement. 30 défauts trouvés à la relecture et aux essais, corrigés. | « Un projet en ligne s'ouvre par son adresse » |
| 23/12/2026 | P0-09, le moteur | VYRON savait parler à un agent externe et copier le projet, mais pas répondre à ses demandes. | Il travaille dans une copie et chaque demande pose une question : sans réponse, c'est non. Une demande illisible ne peut pas être acceptée ; un lien montre le vrai fichier ; les mots de passe de l'environnement ne lui sont pas donnés ; « Arrêter » l'arrête en 3 secondes, même s'il écrit sans fin. 6 défauts trouvés à la relecture, corrigés. | « Agents externes et comptes de projets : les moteurs » |
| 23/12/2026 | P0-17, le moteur | Il fallait connaître l'adresse d'un projet. | `vyron-forge` sait à qui est un jeton et donne vos projets, sur GitHub, GitLab, Gitea et Forgejo ; le jeton ne part que vers son serveur. 7 défauts trouvés à la relecture, corrigés. Aucun vrai compte essayé. | le même |
| 23/12/2026 | P0-02, première étape | Dans un dossier non approuvé, onze chemins lançaient encore un programme : Test Radar, Build Flow, Performance Observatory, Code Playground, les carnets, l'aperçu en direct, les studios, Neovim… | Ils refusent tous, avec la même phrase et la façon d'approuver. | « Phase 0 : les défauts sérieux » |
| 23/12/2026 | P0-02, trouvé à l'essai | Un outil qui refusait ne disait rien : la phrase était en bas de l'écran, cachée par sa propre fenêtre. | Les avertissements et les erreurs passent au-dessus de la fenêtre ouverte. | le même |
| 23/12/2026 | P0-04 | Sous Windows (essayé avec Wine), « Arrêter » attendait plus de 10 s et laissait tourner ce que la commande avait lancé. | Tout s'arrête, et aucun programme de fond n'ouvre de fenêtre noire. | le même |
| 23/12/2026 | P0-07 | Une mise à jour ratée sous Windows pouvait laisser un raccourci qui n'ouvre rien. | L'ancien VYRON revient, ou l'écran dit où il est. | le même |
| 23/12/2026 | P0-08 | Onze valeurs perdues, périmées ou trompeuses dans les vues. | Corrigées, chacune avec un test. | le même |
| 23/12/2026 | P0-03 | Au moins dix-huit fonctions envoyaient le texte tel quel au modèle, secrets compris. | Une seule porte les cache ; les vraies valeurs reviennent dans le code rendu ; un fichier privé demande votre accord. | « Aucun secret reconnu ne part chez un modèle » |
| 23/12/2026 | P0-17, la fenêtre | Pour ouvrir un projet en ligne, il fallait taper son adresse. | Vous connectez un compte une fois, puis vous choisissez dans la liste de vos projets ; oublier le compte efface son jeton. 14 défauts trouvés à la relecture, corrigés avec un test. Aucun vrai compte essayé. | « Vos comptes et la liste de vos projets en ligne » |
| 23/12/2026 | P0-02, la fin | Approuver un dossier très large valait pour chaque projet qu'il contient, et l'agent pouvait lancer des commandes dans un dossier non approuvé. | Les deux sont fermés, avec un test qui attrape l'outil qui oublie de demander. 16 défauts trouvés à la relecture, corrigés. | « Rien ne s'exécute dans un dossier non approuvé, l'agent compris » |
| 23/12/2026 | P0-02, trouvé en chemin | « Mettre dans le terminal sans lancer » lançait quand même la commande si le terminal n'était pas encore ouvert. | La commande est seulement écrite, même sur plusieurs lignes. | le même |
| 23/12/2026 | P0-07, sous Windows | L'essai n'avait passé que sous Linux. | Il passe sous Windows dans la CI : l'ancien programme reste à sa place quand la mise à jour échoue. | « Réunir le pied de page et l'application installable de master » |
| 23/12/2026 | Trouvé en chemin | Des essais de la fenêtre échouaient au hasard : Port Monitor, essayé à côté, rendait visite à leurs faux serveurs. | Cette visite est laissée de côté ; 36 passages sur 36, six à la fois. | « Rien ne s'exécute dans un dossier non approuvé, l'agent compris » |
| 23/12/2026 | P0-21 | Le site annonçait l'arrêt sur les erreurs, mais VYRON n'en demandait aucun ; pas d'arguments ; l'environnement Python du projet était ignoré. | L'arrêt montre la ligne et la raison ; arguments et environnement pris en compte. 6 défauts trouvés à la relecture, corrigés, dont un programme arrêté après 60 s sous GDB. | « Le débogueur s'arrête sur l'erreur, chaque programme dit d'où il vient, le site dit vrai » |
| 23/12/2026 | P0-14 | Tous les paquets d'essai s'appelaient « 0.1.0 » ; le site annonçait un index de recherche et d'anciennes phases. | Le commit est dans le nom du paquet, dans « À propos » et dans le rapport de bogue ; le site suit le code, et un test compare ses chiffres. | le même |
| 23/12/2026 | P0-13, étape 1 | Un changement cassé sous Windows arrivait sur la branche principale : la fusion n'attendait pas ces tests, et une fusion a précédé de 12 minutes l'échec de Windows. Une version n'attendait pas la recherche des failles. | La fusion attend Windows, une version attend tout, et chaque commit dit où il a été vérifié. | « Rien de cassé sous Windows n'arrive sur la branche principale » |
| 23/12/2026 | P0-02, P0-04 | Un seul essai rouge sous macOS : il supposait que la machine dort exactement le temps demandé. | Les essais des deux points passent sur les trois systèmes. L'essai fautif compare chaque réponse à sa vraie limite, et attrape deux défauts mis exprès. | « P0-02 et P0-04 cochés : vus sur les trois systèmes » |
| 23/12/2026 | P0-09, P0-10 | VYRON savait faire travailler un agent externe dans une copie, mais personne ne pouvait en ajouter un ni lui parler. Trouvé en chemin : l'enregistrement automatique écrasait un fichier changé ailleurs pendant que VYRON était fermé. | On l'ajoute par un formulaire, on le choisit au-dessus de sa question, on répond à ses demandes, on relit morceau par morceau. S'il plante au milieu, ce qu'il avait fait reste à relire. Un fichier changé des deux côtés n'est plus écrasé sans vous. 44 essais dans la fenêtre avec un faux agent. | « Le panneau des agents externes » |
| 23/12/2026 | P0-12, étape 3 (début) | Sous Windows, les guillemets d'une commande étaient changés en route, et dans un projet sur le réseau elle partait dans le dossier de Windows. Sur tous les systèmes, annuler dans Git les changements de `[id].js` pouvait aussi annuler ceux de `i.js`. | La commande arrive telle qu'elle est écrite. Là où `cmd` ne peut pas travailler (réseau, chemin trop long, nom réservé), elle est refusée et VYRON dit pourquoi. Git prend les noms de fichiers tels quels. À confirmer par les tests Windows de la CI. | « Sous Windows, une commande arrive telle qu'elle est écrite » |
| 23/12/2026 | P0-20, étape 8 (début) | Un jeton d'Atlassian ou d'Azure DevOps, collé sans un mot comme « token » à côté, partait en clair chez un modèle. Le lien d'un commit sur Bitbucket ouvrait une mauvaise adresse. | Ces jetons sont masqués partout, et signalés dans le code. Le lien est juste. | « Les jetons d'Atlassian et d'Azure DevOps sont masqués » |
| 23/12/2026 | P0-16 | Quand quelqu'un avait publié avant vous sur la même branche, VYRON refusait d'écraser son travail, mais ne proposait rien d'autre qu'une nouvelle branche. | VYRON copie d'abord votre travail à part, fait entrer les changements des autres, montre les conflits à régler fichier par fichier, puis publie. Votre travail revient comme avant en deux clics. Arrêté de force à chaque étape pendant les essais, il n'a perdu aucun fichier. La relecture a trouvé 13 défauts, tous corrigés. Reste à voir sous Windows et macOS, puis sur de vrais sites. | « Reprendre en ligne ce que d'autres ont changé » |
| 23/12/2026 | P0-15 | La publication d'une version n'avait jamais été essayée en entier. Les notes étaient la liste des commits, et rien ne vérifiait les fichiers avant leur signature. | Une répétition installe une version 0.0.1, la fait passer à 0.0.2 depuis un faux site, et vérifie qu'une mise à jour mal signée ou modifiée est refusée. Rien n'est publié et la vraie clé ne sert pas. Réussi sous Linux : programme seul, AppImage, .deb et .rpm. Les notes de la première version sont écrites en trois langues. La relecture a trouvé 9 défauts, tous corrigés. Reste à la voir passer sous Windows et macOS. | « La répétition d'une version, sans rien publier » |
| 23/12/2026 | P0-11 | Pour ajouter un agent externe, il fallait connaître le chemin de son programme et ses arguments. On n'apprenait qu'à la première demande s'il marchait, s'il fallait se connecter, ou quels modes il avait. | On tape son nom, VYRON trouve le programme. Un bouton « Vérifier » le lance dans un dossier vide, sans lui donner le projet, et dit ce qui manque. On s'y connecte de là, et l'on choisit son mode d'après ses propres descriptions. La relecture a trouvé 9 défauts, tous corrigés. Reste l'essai avec de vrais agents. | « Trouver, vérifier et connecter un agent externe » |
| 23/12/2026 | P0-05 | Un fichier que Git ne connaissait pas, effacé par l'agent, était perdu dès que VYRON se fermait. | Avant de changer ou d'effacer un fichier, VYRON en garde une copie, 30 jours au plus et dans la limite de 1 Go. La fenêtre « Fichiers touchés par l'agent » les montre, même après un redémarrage : remettre, voir, enregistrer ailleurs. Cela vaut aussi pour ce que vous acceptez d'un agent externe. Les relectures ont trouvé 12 défauts avec P0-06, tous corrigés. | « Ce que l'agent change ou efface se retrouve » |
| 23/12/2026 | P0-06 | Un fichier d'état coupé en deux pendant l'écriture faisait oublier les dossiers récents, les onglets et la confiance accordée, sans un mot. | L'écriture est sûre, et VYRON reprend la copie d'avant en vous le disant. Deux fenêtres ne s'effacent plus leurs textes non enregistrés. Un exemple de chaque fichier que VYRON écrit est gardé dans les tests. | « Un fichier abîmé ne fait plus tout oublier » |
| 23/12/2026 | P0-16 | Trois essais des projets en ligne échouaient sous Windows, et deux sous macOS. Une connexion coupée pendant la réception d'un projet s'affichait « unpack-objects failed ». | VYRON dit que le serveur n'est plus joignable, avec les mots de Windows aussi, et sinon la cause que Git donne. Un essai supposait l'ordre des octets de Linux, un autre copiait un dépôt que Git rangeait en même temps sous macOS : corrigés. Les deux autres recevaient un gros fichier du serveur d'essai, qui ferme maintenant sans rien couper : à confirmer sous Windows. | « Une connexion coupée est dite clairement » |
| 23/12/2026 | P0-18 | Retirer une copie en ligne ne regardait ni les commits d'un rebase arrêté, ni les fichiers que Git cachait, et effaçait pour de bon. L'historique complet ne pouvait pas venir. | Une copie n'est effacée que si tout est en ligne. Du travail non publié la garde entière ; des fichiers ignorés ou présents ici seulement sont annoncés, puis vont à la Corbeille. Tuée à plus de 1 200 moments, une suppression n'a jamais rien perdu. Cinq défauts trouvés à la relecture, tous corrigés. | « Une copie en ligne ne s'enlève jamais avec du travail non publié » |
| 23/12/2026 | P0-20 | Une page web (connexion, erreur) à la place d'un projet donnait « projet vide », et une publication qui y répondait restait incertaine. | VYRON dit que l'adresse répond par une page web et propose de se connecter autrement ; une publication ainsi refusée est dite non partie. | « Une page web n'est plus prise pour un projet vide » |
| 23/12/2026 | P0-05 | Un projet ouvert par un lien, ou par un nom court de Windows : le chemin écrit ainsi par l'agent était pris pour un chemin hors du projet, et un essai échouait sous Windows. | L'agent lit le projet sous le nom par lequel il a été ouvert ; ce qui lui est fermé le reste. | « L'agent reconnaît le projet sous le nom par lequel il a été ouvert » |
| 23/12/2026 | P0-20 | Bitbucket ne s'ouvrait que par l'adresse d'un projet. « Copier le lien vers les lignes » menait à une page absente pour Azure DevOps et Bitbucket Data Center. | Un compte bitbucket.org se connecte par jeton et ses projets se listent, espace par espace ; un espace qui refuse ne cache pas les autres. Les liens mènent à la bonne page. Sept défauts trouvés à la relecture, tous corrigés. Essayé sur une imitation du site seulement, et l'écran le dit. | « Bitbucket Cloud donne la liste de ses projets » |
| 23/12/2026 | P0-12 | Vingt-quatre modules attendaient sous Windows, et rien ne disait ce qui y échouait. | Douze modules de plus y sont essayés à chaque fusion ; la CI essaie les autres, sous Windows et macOS, et nomme ce qui échoue. Cinq défauts de VYRON corrigés en chemin, dont une image Markdown qui faisait contacter un autre ordinateur par Windows, rien qu'en regardant. | « Douze crates de plus sont essayées sous Windows » |
| 23/12/2026 | P0-16 | Sous Windows, un seul fichier au nom impossible (`quoi?.txt`, `nul.txt`) publié par un collègue empêchait de recevoir tous les changements. | Les autres fichiers arrivent ; celui-là reste en ligne, et VYRON le dit. | « Un nom impossible pour Windows n'empêche plus de recevoir le reste » |
| 23/12/2026 | P0-15 | La répétition n'avait réussi que sous Linux. | Elle réussit aussi sous Windows (programme seul et .msi) et sous macOS (programme seul et .dmg) : la version 0.0.1 s'installe et devient la 0.0.2, et une mise à jour mal signée ou modifiée est refusée. Les notes de version ont été relues dans les trois langues. Le point est coché. | « La répétition générale a réussi sur les trois systèmes » |
| 24/12/2026 | P0-18, P0-12 | Reprendre un projet en ligne que cette fenêtre venait de fermer pouvait échouer : si Git était lent, VYRON le disait ouvert dans une autre fenêtre. Quatre essais de l'interface échouaient de temps en temps sur une machine chargée. | VYRON attend que sa propre lecture finisse. Les essais attendent que la fenêtre n'ait plus rien à faire, et ils réussissent aussi sur une machine chargée. | « VYRON ne se prend plus pour une autre fenêtre quand il reprend un projet en ligne » |
| 24/12/2026 | P0-18 | Rien ne listait les projets en ligne gardés sur l'ordinateur, et on ne pouvait pas les retirer. Historique, Hotspots et Knowledge Map refusaient ces projets. | Une fenêtre les liste avec leur taille et ce qui n'est pas en ligne. Retirer est refusé quand du travail serait perdu : document pas enregistré, texte resté dans Neovim, terminal ou agent, autre fenêtre. L'historique vient sur demande, puis la commande demandée s'ouvre seule. Vingt défauts trouvés par deux relectures, tous corrigés. | « Mes projets en ligne : les retrouver, les mettre à jour, les retirer sans rien perdre » |
| 24/12/2026 | P0-12 | Douze modules attendaient encore sous Windows. Port Monitor n'y voyait aucun port si Windows n'était pas en anglais, Code Playground et Game Studio pouvaient ouvrir la boutique au lieu de Python, et une visite guidée ou un jeu nommé « Con » ne pouvait pas y être enregistré. | Sept modules de plus y sont essayés à chaque fusion, et ces défauts sont corrigés. Un lien Markdown vers un autre disque est écrit en entier. Restent cinq modules, dont l'interface. À confirmer par les tests Windows de la CI. | « Sept crates de plus sont essayées sous Windows, et Python y est trouvé » |
| 24/12/2026 | P0-05, P0-16, P0-12 | Écrits, mais pas encore vus sur les trois systèmes. Sous macOS, 24 modules attendaient. | Les essais passent sous Linux, Windows et macOS : P0-05 et P0-16 sont cochés. Quatorze modules de plus sont essayés à chaque fusion sous macOS, où ils passent tous. P0-06 attend encore : un de ses messages ne s'affiche pas sous Windows. | « Quatorze crates de plus sont essayées sous macOS » |
| 24/12/2026 | P0-20 | Azure DevOps ne s'ouvrait que par l'adresse d'un projet, et un même jeton aurait servi à deux organisations. Un refus de Bitbucket ou d'Azure DevOps s'affichait avec les mots bruts de Git. | Vous donnez l'organisation, ou l'adresse du serveur de l'entreprise, et un jeton : vos projets se listent. Un jeton ne sert qu'à l'organisation pour laquelle il a été donné. Les refus sont dits en clair, dans les trois langues ; un dépôt désactivé n'est plus pris pour un droit qui manque. Quatre défauts trouvés à la relecture, tous corrigés. Essayé sur une imitation du site seulement, et l'écran le dit. | « Azure DevOps donne la liste de ses projets » |
| 24/12/2026 | P0-21 (suite) | Avec LLDB, cocher « S'arrêter aussi sur les erreurs que le programme rattrape » pendant qu'un programme C++ tournait pouvait figer le débogueur pour de bon : il se bloquait lui-même, environ une fois sur cinquante. Avec GDB, la même demande faite pendant le démarrage pouvait se perdre. | VYRON met le programme en pause un instant, donne la consigne, puis le laisse continuer. Une demande faite pendant le démarrage est transmise dès que le programme tourne. Deux essais échouent sans la correction ; 380 essais sur 380 passent avec le vrai LLDB. | « Le débogueur ne se fige plus quand on lui demande de s'arrêter sur les erreurs » |
| 24/12/2026 | P0-19, étapes 1 à 6 (le moteur) | Un projet en ligne se téléchargeait toujours en entier. | Le moteur ouvre un projet sans en télécharger les fichiers (300 000 fichiers : 1,8 s, sur un serveur local), puis apporte ceux qu'on lui demande. Un fichier non téléchargé n'est jamais lu comme vide ni publié comme supprimé, même après une coupure à n'importe quelle étape. Douze défauts trouvés à la relecture, tous corrigés avec un essai. Rien n'est encore proposé à l'écran : la fenêtre vient ensuite. | « Le moteur des très gros projets en ligne » |
| 24/12/2026 | P0-20, étapes 7 et 9 | Les projets d'un serveur Bitbucket d'entreprise ne se listaient pas. Le guide, le premier écran et le site ne nommaient ni Bitbucket ni Azure DevOps. La mention « Non essayé » manquait pour GitHub, GitLab, Gitea et Forgejo, qui ne l'ont pas été non plus avec un vrai compte. | Ils se listent, s'ouvrent et se publient comme les autres, même quand le serveur est rangé dans un sous-dossier de son site. Le guide dit les droits du jeton pour chaque site. « Non essayé » s'affiche partout où c'est vrai. Huit défauts trouvés à la relecture, tous corrigés. Essayé sur une imitation seulement. | « Le serveur Bitbucket des entreprises donne la liste de ses projets » |
| 24/12/2026 | P0-12 | Sous Windows, l'interface échouait à 28 de ses essais. Des chemins s'affichaient avec « \\\\?\\ » devant ; un fichier du projet nommé par une boîte de dialogue n'était pas reconnu ; un texte gardé dont le fichier avait disparu changeait de fins de ligne. | Ces défauts sont corrigés, avec un essai pour chacun. Git, le terminal et les panneaux sont essayés à chaque fusion sous Windows. Restent l'interface et le programme lui-même : la CI les essaie à part, et dira pourquoi la Corbeille refuse. Quatre défauts trouvés à la relecture, tous corrigés. | « Trois crates de plus sont essayées sous Windows, et les chemins s'y lisent » |
| 24/12/2026 | P0-12 | Dix modules attendaient encore sous macOS. | Huit y passent tous leurs essais (577) et y sont lancés à chaque fusion. Restent l'interface, où sept essais échouaient, et le programme lui-même. | « Huit crates de plus sont essayées sous macOS » |
| 24/12/2026 | Défaut vu pendant P0-20 | Une fenêtre ouverte par-dessus VYRON laissait passer la souris : un clic à côté agissait sur la page derrière, et pouvait changer le thème. La touche Tab allait aussi aux boutons de derrière. | La page derrière ne reçoit plus ni clic, ni molette, ni Tab, pour toutes les fenêtres. En se fermant, une fenêtre rend le clavier à ce qui l'avait. Cliquer à côté de la fenêtre qui demande un nom de fichier ne perd plus ce qui était écrit. Quatre défauts trouvés à la relecture, tous corrigés ; vingt essais ajoutés. | « Une fenêtre ouverte garde la souris et le clavier » |
| 24/12/2026 | P0-18, P0-12 | Sous Windows, 3 essais de l'interface sur 778 échouaient. Pour deux d'entre eux, la Corbeille refusait le dossier d'un projet en ligne : « accès refusé ». | VYRON réessaie pendant une seconde quand un autre programme semble tenir un fichier du dossier, et le refus ne montre plus de texte technique. À confirmer sous Windows : si la Corbeille refuse encore, l'essai dit quel fichier bloque. Le troisième essai allait plus vite que l'éditeur. | « La Corbeille de Windows est redemandée » |
| 24/12/2026 | P0-19, P0-12 | Lancé pour la première fois sous Windows, le moteur des très gros projets y échouait à 8 essais. Un vrai défaut : un fichier nommé `docs/b:c` y perdait son dossier et devenait un chemin d'un autre disque. | Le fichier garde son dossier. Un téléchargement arrêté tout de suite ne commence plus. Les autres essais comparaient des chemins écrits avec `/` à ceux de Windows. | « Le moteur des très gros projets passe sous Windows » |
| 24/12/2026 | P0-19, P0-12 | Un projet en ligne s'ouvrait en entier ou pas du tout. Et si une partie manquait sur l'ordinateur, rien ne l'aurait dit dans la fenêtre, ni aux outils, ni aux agents. | « Choisir les dossiers… » montre tout le projet et ne télécharge que ce que vous cochez. Un fichier resté en ligne se voit en gris avec un nuage ; l'ouvrir propose de le télécharger. Recherche, outils et agents disent combien de fichiers ils n'ont pas lus, et rien n'est écrit à la place d'un fichier jamais vu. Essai complet avec 2 309 fichiers : 2 changés et publiés, aucun perdu. Seize défauts trouvés à la relecture, tous corrigés. Les essais de l'interface ne dépendent plus des serveurs de langage installés sur la machine. | « Choisir ce qu'on télécharge d'un très gros projet » |
| 24/12/2026 | Petits défauts notés pendant la phase 0 | Un débogueur bloqué, et le programme qu'il lançait, restaient ouverts après VYRON. Un fichier privé lu par une commande de l'agent n'était pas retenu comme tel. Un dossier non approuvé affichait « Pas de dépôt Git ». Les tailles étaient écrites « 2.2 KB » en français. À 700 points de large, les deux côtés de la barre d'état se chevauchaient. Échap ne fermait pas les réglages. | En se fermant, VYRON arrête ce qu'il a lancé, en une seconde ou deux. Un fichier privé qu'une commande nomme ou montre est retenu, et l'accord est demandé avant qu'il parte. La barre dit « Git attend votre accord », écrit « 2,2 Ko » et cède de la place dans l'ordre. Échap ferme les réglages. Quinze défauts sur seize, chacun avec son essai ; trois autres trouvés à la relecture, corrigés. Laissé de côté : un avertissement réglé reste ses huit secondes. | « Petits défauts : fermeture, fichiers privés, barre d'état » |
| 24/12/2026 | P0-06, P0-12 | P0-06 attendait un message jamais vu sous macOS. Deux crates attendaient encore sous Windows et macOS : l'interface et le programme lui-même. | Le message s'affiche sous macOS : P0-06 est fait. Le programme passe sur les deux systèmes et rejoint les essais obligatoires. À l'interface, il restait 2 échecs sur 481 essais sous Windows et 2 sur 499 sous macOS, tous dans les essais eux-mêmes (raccourcis du Mac, attente trop courte) ; ils sont corrigés. Elle rejoindra les autres après un passage sans échec. | « Le programme est essayé aussi sous Windows et macOS » |
| 24/12/2026 | P0-19, P0-12 | Sous Windows, un projet ouvert par une partie de ses dossiers était refusé par Git quand son chemin venait du disque sous sa forme longue (`\\?\C:\…`). Sept essais de l'interface sur 863 échouaient, dont cinq pour cette raison. | Le chemin est donné à Git sous la forme qu'il lit, avec un essai. Les deux autres essais comparaient des fins de ligne de Linux et un dossier écrit de deux façons. À confirmer sous Windows. | « Une copie partielle s'ouvre aussi depuis la forme longue d'un chemin Windows » |
| 24/12/2026 | Python et Go, langages de la plateforme (votre demande) ; P3-13 | Rust était le seul langage permis pour la plateforme, alors que des scripts étaient déjà en Python, sans contrôle. Dans l'éditeur, F5 refusait Go ; un projet Python n'avait pas de tâches ; ni Python ni Go ne proposaient de lancer un test au bout de sa ligne ; Pyright ne voyait pas ce qui est installé dans le projet ; Test Radar taisait un paquet Go qui ne compile pas et des échecs de pytest. | La règle dit où va chaque langage (`docs/architecture/vision-plateforme.md`), et la CI essaie les scripts Python. F5 débogue Go avec Delve, et tous ces manques sont comblés, avec un essai pour chacun. Reste à essayer sous Windows et macOS. | « Python et Go, langages de la plateforme » |
| 24/12/2026 | P0-19 | Un gros fichier gardé par Git LFS s'ouvrait comme trois lignes de texte, et rien ne permettait de le télécharger. | Le moteur en télécharge un seul, à la demande, dit où il en est et s'arrête quand on veut. Ce qui arrive est vérifié avant de prendre la place du texte ; un fichier changé entre-temps n'est pas remplacé. Le jeton ne part que vers votre serveur, et l'adresse signée du fichier n'est écrite dans aucun journal. Sept défauts trouvés à la relecture, corrigés. Reste la page dans la fenêtre, et de vrais serveurs. Publier un gros fichier modifié reste refusé. | « Le moteur des gros fichiers LFS » |
| 24/12/2026 | P1-01 | Rouvrir une seule fois un paquet d'avant le 20 décembre effaçait la liste des dossiers de confiance. Au retour, la version récente croyait à un premier lancement et les approuvait tous, même un dossier refusé. Le journal de travail mis en pause repartait si l'état était perdu. | La liste revient de la copie d'avant, sans aucun dossier refusé ; si rien ne la dit, aucun dossier n'est approuvé, et VYRON le dit une fois. Ce qu'une version ne connaît pas est gardé tel quel. Le journal reste en pause. Essayé avec le vrai code de six anciennes versions. Six défauts sur sept de la relecture corrigés. Restent deux cas : le dernier compte oublié dans un paquet du 23 décembre revient dans la liste, sans son jeton ; et un tout premier lancement approuve les dossiers connus, mais le dit. | « Une ancienne version ouverte entre-temps n'approuve plus rien » |
| 24/12/2026 | P1-01 | Changer un réglage effaçait du fichier tout ce que cette version ne connaît pas ; la mémoire du projet, le débogueur et les extensions faisaient de même. Un raccourci vers une commande inconnue empêchait d'enregistrer tous les réglages. | Ce qui n'est pas compris est gardé tel quel et ne décide de rien. Un fichier écrit par une version plus récente n'est plus touché, et une phrase le dit. Une clé d'API qui n'a pas pu être gardée le dit aussi, au lieu d'annoncer le contraire. La règle est écrite dans [l'architecture](architecture-cible.md), et un test refuse un nouveau fichier oublié. Six défauts trouvés à la relecture, corrigés. | « Les réglages et la mémoire traversent les versions » |
| 24/12/2026 | P0-19 | Le moteur savait télécharger un gros fichier LFS, mais rien ne le proposait à l'écran : le fichier s'ouvrait toujours comme trois lignes de texte, que « Remplacer dans tout le projet » pouvait même modifier. | L'ouvrir montre une page avec sa taille et « Télécharger », puis la progression et « Arrêter ». Le fichier s'ouvre ensuite comme les autres. Un fichier renommé avant son téléchargement se télécharge quand même. Remplacer, comparer et l'agent de VYRON ne touchent plus à ces trois lignes. Huit défauts trouvés à la relecture, corrigés, dont un qui rouvrait les onglets dans un autre ordre. Essai complet dans la vraie application, avec un serveur local ; de vrais serveurs restent à essayer. | « Les gros fichiers LFS se téléchargent depuis la fenêtre » |
| 24/12/2026 | P0-19, P0-12 | Sous Windows, les 7 échecs de l'interface ont disparu, mais 2 essais y échouaient encore. Un vrai défaut : Git recevait aussi, par ses variables, un chemin sous la forme longue (`\\?\C:\…`), et un projet ouvert par une partie de ses dossiers pouvait être refusé. | Tous les chemins donnés à Git ainsi passent par la même règle, et un essai refuse le prochain oubli. L'autre échec était celui d'un essai : un long nom de dossier poussait un bouton hors de l'écran. Sous macOS, 5 essais comparaient deux écritures du même chemin ; ils passent dans les mêmes conditions sous Linux. À confirmer dans la CI. | « Git reçoit partout un chemin de Windows qu'il sait lire » |
| 24/12/2026 | P3-13, P0-12 | Toute l'interface essayée avec un dossier temporaire au nom très long : le débogueur de Go n'y démarrait jamais, sans dire pourquoi (sur Mac et Linux, son point de rendez-vous a une longueur maximale), et la question « Supprimer quand même ? » d'un espace de travail avait ses boutons hors de la fenêtre. | Le rendez-vous se fait ailleurs quand le chemin est trop long, dans un dossier que vous seul pouvez ouvrir. Les réponses passent sous la question quand elles ne tiennent pas à côté. | « Un très long chemin n'empêche plus de déboguer ni de répondre » |
| 24/12/2026 | Langages | Rythme ne servait qu'au site ; Go et Python venaient d'être ajoutés. | À votre demande, Rust, Rythme, Go, Python et Shell servent tous à la suite, chacun là où il est le plus rapide et le plus précis, sans rien réécrire. P4-11 ajouté : écrire une extension en Rythme. | « Cinq langages pour la suite, Rythme compris » |
| 24/12/2026 | P1-02 | Un projet renommé perdait sa courbe de santé, ses tests passés, le contrôle de ses dépendances et ses versions enregistrées ; son index était refait, et trois textes renvoyés au serveur qui le calcule. | Tout suit le projet. Deux copies ne se mélangent pas, même quand elles échangent leurs noms ; un dossier mis à la place d'un autre n'en reprend rien ; la confiance reste liée au chemin. Relecture : onze défauts trouvés, neuf corrigés, deux gardés et expliqués dans l'architecture de la plateforme. | « Un projet déplacé garde son histoire » |
| 24/12/2026 | Langages | Pour Rust, Rythme, Go et Python, VYRON n'offrait pas la même chose : `F5` ne déboguait les tests qu'en Go, un clic pour lancer manquait en Rust et en Rythme sans leur serveur, l'agent « prouvait » un changement en Rythme ou en Python avec les tests de Rust, et une clé écrite dans un fichier Rythme n'était pas vue. | Quinze écarts comblés, autant que chaque langage le permet. `F5` lance les tests en Rust, en Go et en Python ; l'agent lance les tests du bon dossier ; Python se met en forme avec ruff et se teste sans pytest ; le Security Scanner lit Rythme. Relecture : neuf défauts trouvés et corrigés. Reste : déboguer les tests d'un fichier Rythme (à faire dans Rythme). | « Rust, Rythme, Go et Python à égalité » |
| 24/12/2026 | P4-11 | Une extension s'écrivait seulement en Rust, ou à la main en WebAssembly. Aucun script Shell ni aucun workflow n'était contrôlé. Le site exporté pouvait être vide sans que la CI le dise. | Une extension tient dans un fichier Rythme ; une première, « Listes », est livrée. Un seul interpréteur sert à toutes : 0,8 Mo de plus, 2 s et 50 Mo de mémoire la première fois qu'on en utilise une, rien sinon. Une erreur est dite avec sa ligne, en français. ShellCheck et actionlint contrôlent les scripts et les workflows ; l'export du site s'arrête s'il manque quelque chose. Relecture : sept petits défauts trouvés et corrigés. | « Une extension peut s'écrire en Rythme » |
| 24/12/2026 | P0-12 | Sous Windows, les essais de l'interface tournaient à part et ne retenaient rien : un défaut pouvait rejoindre `master` sans que personne le voie. | Ils ont leur propre tâche, et une fusion comme une version l'attendent. Un essai récent y échouait encore (Git ne crée pas de dossier depuis un chemin `\\?\C:\…`) : corrigé. Relecture : 42 façons d'affaiblir ce contrôle essayées exprès, 18 passaient inaperçues, toutes sont maintenant refusées. Reste l'interface sous macOS. | « Une fusion attend aussi l'interface sous Windows » |
| 24/12/2026 | P1-03 | En changeant de projet, une tâche en cours pouvait finir dans le mauvais : un message de commit, une note, la commande à relancer, l'autorisation d'envoyer une variable par le client HTTP passaient au projet suivant. Un espace de travail créé dans un dossier non approuvé pouvait devenir approuvé. | Chaque partie de VYRON apprend le changement au moment où il arrive. Ce qui tournait est arrêté et dit avec le nom de son projet ; ce que vous écriviez vous attend dans le sien. Un nouvel outil ne peut plus l'oublier : sans cela il ne compile pas. Relecture : dix défauts trouvés, reproduits et corrigés. Limite : un court passage dans un autre projet arrête une compilation mesurée (P1-06 le permettra). | « Le projet a changé : chaque partie l'apprend » |
| 24/12/2026 | Langages | Dans un script Shell, un texte sur plusieurs lignes ou un `$#` se coloraient de travers, un script sans extension n'était pas reconnu, rien ne le lançait d'un clic, et l'agent « prouvait » un script avec les tests de Rust. | Un script se lance depuis sa première ligne et apparaît dans les tâches ; l'agent vérifie sa syntaxe, puis ShellCheck et ses tests bats s'ils sont installés, sans jamais le lancer ; shfmt le met en forme. Relecture : huit défauts trouvés et corrigés, dont un dossier piégé qui figeait Test Radar. Reste : le repli d'un texte `<<FIN`, et rien n'a tourné sous Windows ni macOS. | « Un script Shell a droit aux mêmes égards » |
| 24/12/2026 | P0-12 | Première lecture complète de `06947e5` hors de Linux : trois essais en échec sous Windows, un sous macOS. | macOS : l'essai du serveur muet dépendait de la vitesse de la machine, corrigé. Les trois de Windows sont en cours. | « Le délai d'un serveur muet ne dépend plus de la vitesse de la machine » |
| 26/12/2026 | P1-04 | Ce que l'agent ou un outil récrivait n'apparaissait pas dans Code Timeline, et chaque partie prévenait les autres à la main, chacune avec sa liste. Un outil remplaçait un fichier en lecture seule. | Une seule porte écrit et prévient tout le monde : le document ouvert, Git, l'explorateur, l'aperçu et les réglages suivent aussitôt, et la frise dit « Agent » ou « Outil ». Un fichier protégé est laissé tel quel et nommé, dans la même phrase que ce qui a été fait ; un fichier privé (`.env`, clé) n'est pas gardé dans l'historique. Relecture : six défauts trouvés et corrigés, un septième à l'essai à la main. | « Une seule porte pour écrire un fichier » |
| 26/12/2026 | P1-04 | L'agent, ou une proposition acceptée, remplaçait un fichier en lecture seule comme un autre. | Décision du propriétaire : le fichier reste tel quel. L'agent l'apprend avant que rien ne vous soit demandé, et continue sans lui ; une proposition acceptée le dit, et peut être acceptée de nouveau une fois le fichier déprotégé. Il ne peut pas non plus le supprimer pour le refaire. Annuler reste possible. | « Un fichier en lecture seule reste tel quel, pour l'agent aussi » |
| 26/12/2026 | P0-12 | Trois essais échouaient par moments sous Windows, et les essais des projets en ligne y prenaient 58 minutes : ils lancent Git 305 805 fois. | Les 36 crates sont passées sous Windows. Un essai montrait un vrai défaut (ligne suivante), un autre dépendait de la vitesse de la machine, le dernier d'un Git resté vivant après l'arrêt. VYRON se souvient de ce qui ne peut pas changer dans Git : 141 000 lancements, 113 secondes au lieu de 245 sous Linux, avec les mêmes 591 coupures essayées. Git a sa propre tâche sous Windows ; sa durée reste à mesurer. | « Git est lancé deux fois moins souvent pour un projet en ligne » |
| 26/12/2026 | P1-02 | Sous Windows, deux dossiers créés à quelques millisecondes d'écart ont la même date de création : un projet pouvait prendre l'identité de son voisin. | VYRON note ces voisins et ne donne plus à l'un l'historique de l'autre ; un projet renommé est retrouvé. Essayé sur un disque Linux qui imite Windows, reste à le voir sous le vrai. | le même |
| 26/12/2026 | P0-13 | Restaient trois essais réels à voir. | Tous les trois sont venus d'eux-mêmes dans la CI : un envoi cassé sous Windows refusé, une machine macOS absente annoncée, la recherche des failles lancée seule trois jours de suite. Point coché. | le même |
