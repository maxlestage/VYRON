# VYRON : les contrats

*Ce sur quoi d'autres comptent : une extension, un projet partagé, un VYRON plus ancien ou plus récent. Un contrat ne change pas sans changer de version, et le test `contracts.rs` de `vyron-core` le vérifie à chaque envoi (P1-09, 27/12/2026).*

## Les contrats

| Contrat | Version | Ce que c'est | Qui compte dessus | Sa page |
|---|---|---|---|---|
| `platform-names` | 6.0 | Les noms que les parties de VYRON partagent : projet, document, tâche, changement, permission | les crates de VYRON | [L'architecture de la plateforme](platform-architecture.md) |
| `platform-events` | 1.2 | Ce qui arrive au projet, et qui l'apprend | les crates de VYRON | [Les événements](event-system.md) |
| `extension-api` | 1.9 | Ce qu'une extension reçoit, demande et répond, et son `extension.toml` | les extensions de tout le monde | [Écrire une extension](../guides/fr/write-an-extension.md) |
| `extension-catalog` | 1.4 | L'index signé du catalogue en ligne | VYRON et le site | [Le guide des extensions](../guides/fr/extensions.md) |
| `extension-choices` | 1.2 | Les extensions installées, et ce que vous leur permettez | VYRON | [Le guide des extensions](../guides/fr/extensions.md) |
| `extension-signature` | 1.0 | `extension.sig`, la signature d'une extension par son auteur | qui signe une extension, et VYRON | [Signer une extension](../guides/fr/sign-an-extension.md#le-fichier) |
| `extension-data` | 1.0 | `extensions-kept/`, ce que chaque extension garde : un dossier par extension, un fichier pour tous les projets et un par projet | VYRON | [Écrire une extension](../guides/fr/write-an-extension.md#garder-des-données) |
| `extension-uses` | 1.0 | `extensions-used/`, ce que chaque extension a fait de ses permissions : un dossier par extension, un fichier dedans | VYRON | [Le guide des extensions](../guides/fr/extensions.md#ce-quelle-a-fait-de-ses-droits) |
| `update` | 1.0 | Le fichier signé `vyron-update.json` d'une version | VYRON et la publication | [Ce qu'une version doit passer](../quality/release-criteria.md) |
| `settings` | 1.15 | Les réglages : votre `config.toml`, et le `.vyron/settings.toml` d'un projet | vous, et vos projets | [Le guide des réglages](../guides/fr/settings.md) |
| `theme` | 1.0 | Un thème, dans un fichier `.toml` | vous, et qui écrit un thème | [Le guide des réglages](../guides/fr/settings.md) |
| `project-tasks` | 1.0 | `.vyron/tasks.toml`, les tâches d'un projet | vos projets | [Lancer et déboguer](../guides/fr/run-and-debug.md) |
| `project-architecture` | 1.0 | `.vyron/architecture.toml`, les règles d'un projet : quelle partie peut en utiliser une autre | vos projets, et votre équipe | [Comprendre un projet](../guides/fr/understand-a-project.md) |
| `project-workflows` | 1.9 | `vyron.workflow.toml`, les enchaînements d'un projet | vos projets, et votre équipe | [Les enchaînements](../platform/workflow-engine.md) |
| `project-memory` | 1.2 | `.vyron/memory.json`, les notes d'un projet | vos projets, et votre équipe | [Comprendre un projet](../guides/fr/understand-a-project.md) |
| `state` | 1.4 | `state.toml` : dossiers récents, session, dossiers approuvés | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `api-keys` | 1.0 | Les clés des fournisseurs, quand le trousseau du système manque | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `refused-folders` | 1.0 | `refused.json`, les dossiers à qui vous avez dit non : une liste de chemins | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `unsaved-texts` | 1.0 | Vos textes non enregistrés, retrouvés après une fermeture | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `conversations` | 2.4 | `conversations/`, la conversation de chaque projet avec l'assistant | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `debug-arguments` | 1.0 | Les arguments de vos programmes à déboguer | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `known-projects` | 1.0 | `projects.json`, l'identité de chaque projet | VYRON | [L'architecture de la plateforme](platform-architecture.md) |
| `kept-copies` | 1.0 | Les copies d'avant de ce que l'agent change | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `online-project` | 3.0 | La copie d'un projet ouvert en ligne | VYRON | [Ce que VYRON garde](#les-fichiers-de-vyron) |
| `remote-copy` | 1.0 | La copie d'un dossier d'une autre machine : d'où elle vient, ce qu'il y a là-bas, chaque fichier tel qu'il est arrivé, et ceux qui attendent d'être envoyés | VYRON | [Un projet sur une autre machine](remote-projects.md) |
| `project-history` | 1.9 | Par projet : le journal, la courbe de santé, les tests passés avec leurs images, les lignes qu'ils essaient, les constructions, ce que les commandes ont pris, le dernier contrôle des dépendances | VYRON | [L'architecture de la plateforme](platform-architecture.md) |
| `ai-journal` | 1.0 | `ai-journal/`, ce que l'IA a fait et ce que vous avez répondu : une base SQLite et le repère de sa fin | VYRON | [Ce qui est gardé, et où](storage-architecture.md) |
| `server-api` | 1.1 | `/v1`, ce que VYRON et le serveur d'une équipe se disent, et ce qu'un ordinateur signe | un VYRON et un serveur d'un autre âge | [Le serveur](../platform/server.md#les-chemins) |
| `team-place` | 1.0 | `team.json` et le dossier `team/` : le serveur rejoint, les projets partagés, et ce qui a été réuni en dernier | VYRON | [Travailler à plusieurs](../platform/collaboration.md#avec-un-serveur) |
| `server-base` | 2.0 | `server.db`, ce que le serveur garde : une base SQLite | le serveur | [Le serveur](../platform/server.md) |
| `server-settings` | 1.0 | `server.toml`, les réglages du serveur | qui s'en occupe | [Le serveur](../platform/server.md#le-mettre-en-route) |
| `worker-settings` | 1.0 | `worker.toml`, les projets d'un exécuteur et leurs clés, et `place.json`, sa place sur le serveur | qui s'en occupe | [Le serveur](../platform/server.md#les-exécuteurs) |
| `workflow-history` | 1.7 | `workflows/`, chaque enchaînement lancé : ses étapes, comment elles ont fini et leurs dernières lignes | VYRON | [Ce qui est gardé, et où](storage-architecture.md) |
| `workflows-alone` | 1.0 | `workflows/`, les enchaînements que vous laissez démarrer tout seuls, tels que vous les avez vus | VYRON | [Ce qui est gardé, et où](storage-architecture.md) |
| `deliveries` | 1.0 | `workflows/`, les déploiements partis de cet ordinateur : vers quelle cible, quelle version, et comment ils ont fini | VYRON | [Ce qui est gardé, et où](storage-architecture.md) |
| `kept-artifacts` | 1.1 | `artifacts/`, ce que les étapes ont fabriqué : une fiche par version, qui dit d'où elle vient, et le contenu de chaque fichier | VYRON | [Les fichiers gardés](../platform/artifacts.md) |

## Changer un contrat

- **Ajouter** (un champ facultatif, une fonction, un cas) : version mineure, 1.0 devient 1.1. Un VYRON plus ancien doit continuer à lire le fichier, et garder ce qu'il n'y connaît pas.
- **Changer ou retirer** : version majeure, 1.1 devient 2.0. Pour un fichier, le numéro dans le code (`VERSION`, `FORMAT`) monte aussi : un VYRON plus ancien voit que ce fichier n'est pas pour lui et n'y touche pas. Le nouveau VYRON, lui, lit encore l'ancien format.
- L'interface des extensions suit ses propres règles, plus précises, écrites dans `crates/vyron-extensions/src/api.rs`.

Le test lit la forme du contrat dans le code et la compare à celle gardée dans `crates/vyron-core/tests/contracts/`. S'il échoue, il montre les lignes en trop ou en moins et la version attendue. Donnez cette version ici, dans la table et dans la liste du bas, puis gardez la nouvelle forme :

```sh
VYRON_CONTRACTS=keep cargo test -p vyron-core --test contracts
```

Un fichier du code qui écrit ou lit des données sans être dans un contrat fait échouer le même test : il lui faut une ligne ici, ou une raison dans le test.

**Ce que le test ne voit pas** : un nom qui reste et dont le sens change, une valeur par défaut différente, et le contenu des fichiers écrits à la main au-delà de leurs noms. Les tests de chaque format le vérifient.

## Les fichiers de VYRON

Ils sont dans le dossier de configuration ou de données de VYRON, jamais dans votre projet. Tous suivent les mêmes règles (`vyron_core::safe_file`) : écrits à côté puis mis en place d'un coup, mis de côté s'ils sont abîmés, jamais réécrits si une version plus récente de VYRON les a faits.

Une conversation gardée et la copie d'un dossier d'une autre machine sont réécrites en entier : tout ajout à leur format monte aussi son numéro, pour qu'un VYRON plus ancien n'en efface rien.

Une identité écrite dans l'un d'eux ne donne aucun droit : la confiance d'un dossier se demande et se garde par son chemin.

## Ce qui a changé

| Contrat | Version | Date | Ce qui a changé |
|---|---|---|---|
| `platform-names` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `platform-events` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `platform-events` | 1.1 | 28/12/2026 | `PersonDid` et `Deed` : la personne a enregistré, ou fait un commit (P3-05) |
| `extension-api` | 1.1 | 27/12/2026 | Les extensions écrites en Rythme, ajoutées à la 1.0 |
| `extension-catalog` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `extension-choices` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `update` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `settings` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `theme` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `project-tasks` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `project-workflows` | 1.0 | 27/12/2026 | Première version suivie par le test. Un mot inconnu y est refusé : tout ajout monte aussi `FORMAT` |
| `project-workflows` | 1.1 | 27/12/2026 | `when`, `on`, `limit` et `tries` d'une étape, `at_once` d'un enchaînement (P3-02). `FORMAT` reste à 1 : aucun VYRON publié ne lisait ce fichier |
| `project-workflows` | 1.2 | 28/12/2026 | `ask` et `keys` d'une étape (P3-04). `FORMAT` reste à 1, pour la même raison |
| `project-workflows` | 1.3 | 28/12/2026 | `start` d'un enchaînement (P3-05). `FORMAT` reste à 1, pour la même raison |
| `project-workflows` | 1.4 | 28/12/2026 | `files` et `makes` d'une étape (P3-06). `FORMAT` reste à 1, pour la même raison |
| `project-workflows` | 1.5 | 28/12/2026 | `writes` et `internet` d'une étape (P3-07). `FORMAT` reste à 1, pour la même raison |
| `project-workflows` | 1.6 | 28/12/2026 | `keep` d'une étape (P3-16). `FORMAT` reste à 1, pour la même raison |
| `project-memory` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `state` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `api-keys` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `refused-folders` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `unsaved-texts` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `debug-arguments` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `known-projects` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `kept-copies` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `online-project` | 3.0 | 27/12/2026 | Les grands projets, ouverts par parties ; les formats 1 et 2 se lisent encore |
| `project-history` | 1.0 | 27/12/2026 | Première version suivie par le test |
| `project-history` | 1.1 | 27/12/2026 | `masked` dans les tests passés : les secrets de cette ligne sont masqués |
| `settings` | 1.1 | 27/12/2026 | Les limites d'une mission de l'agent, `[ai.mission]` |
| `settings` | 1.2 | 27/12/2026 | Garder ou non les conversations, `ai.keep_conversations` |
| `platform-names` | 1.1 | 27/12/2026 | Les trois premiers niveaux d'autonomie, qui ne font que retirer des droits à la règle |
| `settings` | 1.3 | 27/12/2026 | Le premier niveau de l'agent, `ai.agent_advice` |
| `state` | 1.1 | 27/12/2026 | Les dossiers donnés aux missions de chaque projet, `agent_folders` |
| `conversations` | 1.0 | 27/12/2026 | Première version : ce qui est dit et fait, sans secret ni texte de fichier |
| `settings` | 1.4 | 27/12/2026 | Une mission dans une copie du projet, `ai.agent_copy` |
| `conversations` | 2.0 | 27/12/2026 | `in_copy` : la mission travaillait dans une copie, perdue avec elle ; le format 1 se lit encore |
| `platform-names` | 2.0 | 27/12/2026 | Une demande sur le réseau dit si elle emporte un fichier privé ou extérieur au projet |
| `project-history` | 1.2 | 27/12/2026 | Le journal garde la fin d'une tâche, `run` et `end` ; un VYRON plus ancien ignore cette ligne |
| `ai-journal` | 1.0 | 27/12/2026 | Première version : une table, un sceau par ligne |
| `platform-names` | 2.1 | 27/12/2026 | L'identité d'un dossier d'une autre machine, `ProjectId::of_remote` |
| `remote-copy` | 1.0 | 27/12/2026 | Première version : `copy.json` et `list.json` |
| `state` | 1.2 | 27/12/2026 | Les dossiers d'autres machines où vous laissez VYRON lancer des programmes, `commands_there` |
| `conversations` | 2.1 | 27/12/2026 | `proved` : si les tests prouvaient le travail d'une mission ; un VYRON plus ancien l'ignore |
| `platform-names` | 2.2 | 27/12/2026 | Le rôle d'un agent, `Specialty`, qui ne fait que retirer des droits, et le refus `NotATest` |
| `conversations` | 2.2 | 27/12/2026 | `specialty` : le rôle de l'agent d'une mission ; un VYRON plus ancien l'ignore |
| `platform-names` | 3.0 | 27/12/2026 | Quatre rôles de plus dans `Specialty` : architecture, développement, débogage, sécurité ; `ALL` a donc une autre taille |
| `platform-names` | 4.0 | 27/12/2026 | Trois rôles de plus dans `Specialty` : performance, documentation, version ; `Kind` dit ce qu'est un fichier, et `held_back` le prend à la place de `test` ; les refus `NotADocument` et `NotOfARelease` |
| `settings` | 1.5 | 27/12/2026 | Combien d'agents travaillent en même temps, `ai.mission.agents` |
| `conversations` | 2.3 | 27/12/2026 | `beside` : les conversations des autres agents du projet ; un VYRON plus ancien les ignore |
| `workflow-history` | 1.0 | 28/12/2026 | Première version : un fichier par exécution, une ligne par événement (P3-03) |
| `workflow-history` | 1.1 | 28/12/2026 | `ask` et les noms de `keys` d'une étape, les fins `refused` et `no_key` (P3-04) |
| `workflow-history` | 1.2 | 28/12/2026 | Les fichiers d'une étape, leur empreinte (`print`) et la fin `unchanged` (P3-06) |
| `workflow-history` | 1.3 | 28/12/2026 | `writes` et `internet` d'une étape, la fin `no_wall` (P3-07) |
| `workflow-history` | 1.4 | 28/12/2026 | `keep` d'une étape, `kept` à sa fin et la fin `unkept` (P3-16) |
| `workflows-alone` | 1.0 | 28/12/2026 | Première version : un fichier par projet (P3-05) |
| `state` | 1.3 | 28/12/2026 | Les projets compilés en Release, `release_folders` (P3-09) |
| `project-history` | 1.3 | 28/12/2026 | `part_of` dans les tests passés : la commande de tous, quand quelques-uns seulement ont été relancés ; un VYRON plus ancien ignore ce champ |
| `project-history` | 1.4 | 28/12/2026 | `tried-lines/`, un fichier par projet : la dernière mesure des lignes essayées par les tests (P3-11) |
| `project-history` | 1.5 | 28/12/2026 | `test-shots/`, un dossier par projet : les images des tests échoués ; `shots` dit leurs noms dans les tests passés, et un VYRON plus ancien ignore ce champ (P3-11) |
| `project-history` | 1.6 | 28/12/2026 | `builds/`, un fichier par projet : les constructions passées et ce qu'elles ont dit (P3-12) |
| `project-history` | 1.7 | 28/12/2026 | `speeds/`, un fichier par projet : le temps et la mémoire de chaque commande observée, avec l'état du code (P3-14) |
| `settings` | 1.6 | 28/12/2026 | Montrer dans la marge les lignes essayées par les tests, `editor.tried_lines` (P3-11) |
| `kept-artifacts` | 1.0 | 28/12/2026 | Première version : une fiche par version, nommée d'après ses fichiers (P3-16) |
| `platform-names` | 4.1 | 28/12/2026 | L'identité d'une version de fichiers fabriqués, `ArtifactId` (P3-16) |
| `kept-artifacts` | 1.1 | 28/12/2026 | `origin` : le commit, les fichiers hors du commit, les commandes, les outils et le système. Absent d'une fiche plus ancienne, et ignoré par un VYRON plus ancien (P3-17) |
| `extension-api` | 1.2 | 28/12/2026 | La permission `storage` et ce qu'une extension garde : `kept_get`, `kept_set`, `kept_forget`, `kept_names` (P4-02a). Une extension faite pour 1.0 ou 1.1 marche sans être touchée |
| `extension-data` | 1.0 | 28/12/2026 | Première version : des textes, chacun sous un nom (P4-02a) |
| `extension-api` | 1.3 | 28/12/2026 | Les permissions `on.open` et `on.save`, et dans une commande `on` et `languages` : elle se lance toute seule (P4-02b). Le module et ce qu'il échange ne changent pas |
| `platform-events` | 1.2 | 28/12/2026 | `Deed::Opened` : la personne a ouvert un fichier dans un onglet (P4-02b) |
| `extension-api` | 1.4 | 28/12/2026 | La permission `panel`, et le panneau qu'une extension décrit : `panel_show`, `panel_field`, `panel_pressed`, et dans le manifeste `panel` et `palette` (P4-02c). Une extension faite pour 1.0 à 1.3 marche sans être touchée |
| `extension-api` | 1.5 | 28/12/2026 | Ce qu'une commande trouve : `problem`, et `problems` dans la réponse en Rythme (P4-02d). Une extension faite pour 1.0 à 1.4 marche sans être touchée |
| `project-workflows` | 1.7 | 28/12/2026 | `extension` d'une étape, avec ses `files` (P4-02d). `FORMAT` reste à 1, pour la même raison |
| `workflow-history` | 1.5 | 28/12/2026 | `extension` d'une étape, `said` d'un endroit trouvé et la fin `unable` (P4-02d) |
| `extension-api` | 1.6 | 28/12/2026 | La permission `service` et la table `[service]` : une seule adresse, avec `service_call`, et `get`, `post` et `ask` en Rythme (P4-02e). Une extension faite pour 1.0 à 1.5 marche sans être touchée |
| `extension-signature` | 1.0 | 28/12/2026 | Première version : la clé de l'auteur, et sa signature de l'empreinte de chaque fichier (P4-04) |
| `extension-choices` | 1.1 | 28/12/2026 | `signer` : qui répond de l'extension installée, VYRON ou la clé d'un auteur (P4-04). Une extension installée avant n'en a pas, et se dit sans signature |
| `extension-catalog` | 1.1 | 28/12/2026 | `signature` d'une extension, facultative : son `extension.sig` (P4-04). Un catalogue écrit pour 1.0 se lit sans être touché |
| `extension-uses` | 1.0 | 28/12/2026 | Première version : pour chaque permission, combien de fois, quand et sur quoi la dernière, et combien de refus (P4-05) |
| `extension-api` | 1.7 | 28/12/2026 | `[needs]`, les autres extensions dont elle a besoin, et `category` (P4-09). Le module et ce qu'il échange ne changent pas ; une extension faite pour 1.0 à 1.6 marche sans être touchée |
| `extension-catalog` | 1.2 | 28/12/2026 | `category` d'une extension, facultative : le moteur quand elle n'est pas dite (P4-09). Un catalogue écrit pour 1.0 ou 1.1 se lit sans être touché |
| `extension-api` | 1.8 | 28/12/2026 | Les modules construits par Go : `_initialize`, et les fonctions de `wasi_snapshot_preview1`, d'un système qui n'a rien (P4-10). Une extension faite pour 1.0 à 1.7 marche sans être touchée |
| `extension-catalog` | 1.3 | 28/12/2026 | `withdrawn`, facultative : les versions retirées du catalogue, et pourquoi (P4-03). Un catalogue écrit avant se lit sans être touché ; un VYRON d'avant lit celui-ci, sans dire ce qui est retiré |
| `settings` | 1.7 | 28/12/2026 | Suivre le thème clair ou sombre du système, `appearance.follow_system`, avec les deux thèmes qu'on y choisissait déjà ; moins d'animations, `appearance.reduce_motion` |
| `settings` | 1.8 | 28/12/2026 | `lends` d'un agent externe, facultatif : ce que VYRON comprend du projet lui est prêté, sauf si vous dites non |
| `settings` | 1.9 | 28/12/2026 | Vos serveurs d'outils (MCP), `ai.servers`, facultatif : leur nom, leur programme, ses arguments, les variables qu'ils peuvent recevoir, et qui s'en sert |
| `workflow-history` | 1.6 | 28/12/2026 | La fin `no_wall_there` : un abri demandé dans le conteneur du projet |
| `project-history` | 1.8 | 29/12/2026 | `contained` dans ce qu'une commande a pris, facultatif : elle tournait dans le conteneur du projet, et ne se compare pas à une mesure de l'ordinateur ; un VYRON plus ancien ignore ce champ |
| `settings` | 1.10 | 29/12/2026 | Prévenir quand un travail se termine ou qu'un agent attend, dans une autre fenêtre : `comfort.call_back`, oui par défaut |
| `project-history` | 1.9 | 29/12/2026 | `unmaintained` dans le dernier contrôle des dépendances : les paquets que plus personne n'entretient, à part des failles ; un VYRON plus ancien ignore ce champ |
| `project-workflows` | 1.8 | 29/12/2026 | `target`, `address` et `back` d'un enchaînement (P8-06, P8-07). `FORMAT` reste à 1, pour la même raison |
| `deliveries` | 1.0 | 29/12/2026 | Première version : un fichier par projet, cinq cents déploiements au plus (P8-06) |
| `settings` | 1.11 | 29/12/2026 | Vos commandes, `commands`, facultatif : leur nom, leur raccourci, et leurs étapes l'une après l'autre (P9-05). Seulement dans vos réglages : un projet n'en apporte pas |
| `conversations` | 2.4 | 29/12/2026 | `then` : les rôles des agents qui continuaient une mission, dans leur ordre (P9-01) ; un VYRON plus ancien l'ignore |
| `extension-api` | 1.9 | 29/12/2026 | `[[themes]]` dans le manifeste, et une extension sans programme qui n'apporte que cela ; `problem_at`, l'endroit exact d'un problème et sa gravité ; `list_files`, les fichiers du projet sans ceux qui gardent des secrets (P9-07). Une extension faite pour 1.0 à 1.8 marche sans être reconstruite |
| `settings` | 1.12 | 29/12/2026 | `extensions.catalogs`, facultatif : les adresses des catalogues que vous ajoutez à côté de celui de VYRON (P9-06). Seulement dans vos réglages : un projet n'en ajoute pas |
| `extension-choices` | 1.2 | 29/12/2026 | `from`, facultatif : l'adresse du catalogue ajouté dont vient l'extension (P9-06). Sans elle, l'extension vient d'un dossier, de VYRON ou de son catalogue |
| `extension-catalog` | 1.4 | 29/12/2026 | Rien de nouveau dans le fichier : VYRON retient, une fois le catalogue lu, l'adresse d'où il vient (P9-06) |
| `settings` | 1.13 | 29/12/2026 | `terminal.theme`, facultatif : le nom du thème du terminal, une palette ou un thème de VYRON. Vide ou inconnu, le terminal suit VYRON. Seulement dans vos réglages : un projet n'en décide pas |
| `settings` | 1.14 | 29/12/2026 | `ai.agent_alone`, facultatif : le niveau 4, seul dans une copie et derrière le mur (P2-10, P2-11). Un VYRON plus ancien l'ignore et demande avant chaque commande |
| `platform-names` | 5.0 | 29/12/2026 | Le niveau `Autonomy::Alone`, et `enclosed` dans `Wish::Run` : derrière le mur, dans une copie, sans Internet. Chaque partie qui demande à lancer un programme dit ce qu'il en est |
| `project-memory` | 1.1 | 29/12/2026 | Les réponses à une note, `replies`, et qui l'a réglée, `settled` (P5-05). Un VYRON d'avant les garde sans les montrer |
| `state` | 1.4 | 29/12/2026 | Ce qui est déjà lu des notes de chaque projet, `notes_read` (P5-08) |
| `platform-names` | 5.1 | 29/12/2026 | `PersonId`, `DeviceId`, `TeamId`, `WorkspaceId` et `ServerId`, pour le travail à plusieurs (P6-04) |
| `server-api` | 1.0 | 29/12/2026 | Première version (P6-01) |
| `server-base` | 1.0 | 29/12/2026 | Première version (P6-01) |
| `server-settings` | 1.0 | 29/12/2026 | Première version (P6-01) |
| `team-place` | 1.0 | 29/12/2026 | Première version (P5-04, P5-07) |
| `platform-names` | 6.0 | 29/12/2026 | `JobId`, le travail donné à un exécuteur (P6-07). Rien n'est retiré |
| `project-memory` | 1.2 | 29/12/2026 | `task` : une note qui est à faire, et par qui (P7-06). Un VYRON d'avant la montre comme une note, et la garde |
| `server-api` | 1.1 | 29/12/2026 | Le rôle `worker`, et le travail donné aux exécuteurs : `/v1/jobs`, `/v1/workspaces/{id}/jobs` ; et où un projet est pour Git, `/v1/workspaces/{id}/address` (P6-07) |
| `server-base` | 2.0 | 29/12/2026 | La table `jobs`. Une base d'avant est complétée à l'ouverture, avec ce qu'elle garde ; un serveur d'avant refuse la nouvelle (P6-07) |
| `worker-settings` | 1.0 | 29/12/2026 | Première version (P6-07) |
| `project-architecture` | 1.0 | 30/12/2026 | Première version : `from`, puis `never` ou `only`, et `why` |
| `project-workflows` | 1.9 | 30/12/2026 | `check = "architecture"` |
| `workflow-history` | 1.7 | 30/12/2026 | `uses` et `nowhere` d'un endroit trouvé : une règle d'architecture enfreinte |
| `settings` | 1.15 | 30/12/2026 | Le `program` d'un serveur d'outils (`ai.servers`) peut être une adresse `https://…` ; la première variable de `keep` est alors celle de sa clé. Un VYRON plus ancien dit que ce programme n'existe pas |
