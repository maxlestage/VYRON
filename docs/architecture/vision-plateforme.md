# VYRON — la vision de la plateforme

*Architecture Next-Gen. « The IDE that understands, builds and evolves software. »*

- **Date** : 23/12/2026
- **Statut** : adoptée comme référence, en cours
- **Origine** : votre document « VYRON — Architecture Next-Gen ». Il décide de l'ambition, des domaines, des règles et de l'ordre des phases. Cette page le met en ordre et dit, en face de chaque demande, ce que le code fait déjà.
- **Vérifiée sur** : le commit `032912a` de la branche `logiciel`, en lisant le code (rien n'a été relancé pour l'écrire). Les états « Aujourd'hui » ont été relus le 30/12/2026.
- **Le travail, point par point** : [la feuille de route 4.0](../feuille-de-route-4.0.md). La phase 0 termine la [3.0](../feuille-de-route-3.0.md), sauf D-02 (le travail par SSH, sur une autre machine), fait en fin de phase 1 : la 3.0 reste ouverte pour ce seul point jusqu'à P1-12.

## Quelques mots, une fois pour toutes
- **Crate** : une brique du programme, avec son nom et son rôle. VYRON en avait 33 le 23/12/2026 ; [combien aujourd'hui](../chiffres.md).
- **Couche** : un étage de l'architecture. Une brique ne s'appuie que sur les étages du dessous, ou sur une brique du même étage quand le schéma le permet. De bas en haut : le **socle**, les **services**, les **briques d'interface**, les **vues**, l'**assemblage** (le programme final).
- **Contrat** : ce que deux briques se promettent (les noms, les données échangées), pour qu'on puisse changer l'une sans casser l'autre.
- **Événement** : un fait annoncé à tous ceux que cela concerne, par exemple « ce fichier vient d'être écrit ».
- **Bac à sable** : une enceinte d'où un programme ne peut pas sortir.
- **Artefact** : un fichier produit par une construction, par exemple un installateur.
- **P95** : 95 fois sur 100, l'opération prend moins que ce temps.

## 1. L'ambition
VYRON n'est plus présenté comme un concurrent de plus parmi les éditeurs. C'est une plateforme complète d'ingénierie logicielle, qui accompagne un projet de sa conception à sa livraison et à sa maintenance : *Beyond the IDE*. Concevoir, développer, comprendre, tester, sécuriser, automatiser, collaborer, livrer, maintenir : tout le cycle.

- **Ambition** — Next-Gen : réinventer l'environnement de développement.
- **IA** — Hybride : autonomie configurable et validation humaine.
- **Périmètre** — Platform : IDE, extensions, automatisation et collaboration.

**La différence fondamentale** : VYRON ne doit pas seulement afficher du code. Il doit comprendre les relations entre le code, l'architecture, les dépendances, les tests, les performances et les décisions techniques.

**La méthode** : faire évoluer ce qui existe, jamais réécrire. Les studios et le moteur d'édition restent. **La priorité absolue** : finir la stabilisation de la 3.0, construire les fondations, puis l'IA hybride et l'orchestration des agents, avant de passer à la collaboration.

## 2. Les neuf domaines
Un domaine est une frontière de responsabilité, pas une grosse brique. Il vit dans les crates existantes, ou dans une nouvelle seulement si cela simplifie vraiment les dépendances.

| Domaine | Responsabilité | Ce qu'il contient | Où il vit aujourd'hui |
|---|---|---|---|
| Experience | Interfaces et espaces de travail | Desktop IDE, Workspace, Command Center, Web Interface | `vyron-ui`, `vyron-app`, `vyron-panel` |
| Code Engine | Édition et compréhension syntaxique | Édition, LSP, DAP, Git | `vyron-editor`, `vyron-editor-view`, `vyron-lsp`, `vyron-dap`, `vyron-git`, `vyron-highlight` |
| Intelligence | IA et agents | Compréhension, IA, agents | `vyron-understand`, `vyron-ai`, `vyron-agent`, `vyron-acp`, `vyron-model-studio` |
| Engineering | Compilation et validation | Build, tests, debug, profiling | `vyron-understand`, `vyron-tools`, `vyron-dap`, `vyron-db`, `vyron-database-studio`, `vyron-game-studio` |
| Security | Protection et conformité | Audit, secrets, conformité | `vyron-security`, `vyron-security-toolkit`, `vyron-deps` |
| Automation | Automatisation des tâches | Workflows, pipelines, tâches | `vyron-workflow`, `vyron-worker`, les tâches de `vyron-filesystem`, les pipelines de `vyron-tools` |
| Collaboration | Travail en équipe | Équipe, revue, partage | `vyron-collaboration`, `vyron-server` ; et ce qui passe par Git, dans `vyron-understand` et `vyron-forge` |
| Ecosystem | Extensions et SDK | Extensions, SDK, catalogue | `vyron-extensions`, `vyron-extension-sdk` |
| Delivery | Livraison et déploiement | Artefacts, release, déploiement | `vyron-artifacts`, la liste des composants (`vyron-deps`), les versions et les paquets (`vyron-understand`) |

Sous les domaines se trouve le cœur de la plateforme : espace de travail, événements, permissions, stockage, planification, API. Le rattachement des crates d'aujourd'hui aux domaines est une proposition.

### Les vingt-deux modules visés
| Module | Ce qu'il fait | Aujourd'hui |
|---|---|---|
| Editor | Édition, plusieurs curseurs, refactorisation | Fait |
| Workspace | Projets, sessions, dispositions | Fait, pour une personne sur un ordinateur |
| Project Intelligence | Graphes, mémoire, analyse | Fait (5.1) |
| AI Assistant | Discussion, explications, suggestions | Fait |
| AI Agents | Agents autonomes et orchestrés | Fait : neuf métiers, plusieurs à la fois ou à la suite, quatre niveaux d'autonomie (5.2) |
| Build Center | Compilation et artefacts | Oui : la compilation, dans une quinzaine de langages ; les artefacts, avec les enchaînements ([les fichiers gardés](../platform/artifacts.md)) |
| Test Center | Tests et rapports | Fait : Test Radar, avec l'historique et les lignes essayées |
| Debug Center | Points d'arrêt et inspection | Fait : huit langages, ici et dans un conteneur |
| Performance Lab | Profilage (où passe le temps) et benchmarks (essais de vitesse) | Fait : Performance Observatory, avec le temps et la mémoire fonction par fonction |
| Security Center | Audit et secrets | Fait : Security Scanner, Code Radar, Security Toolkit |
| Dependency Center | Versions, licences et vulnérabilités de ce que le projet utilise | Dependency Guardian, avec les licences de tous les composants |
| Database Studio | SQL et administration des bases | Fait : requêtes, cellules, schémas, audit, tailles, sessions et entretien |
| Game Studio | Outils de développement de jeux | Fait |
| Model Studio | Modèles d'IA et données | Fait |
| Git Center | Branches, commits, revues | Fait : fusion, branches, copies de travail, demandes de fusion |
| Workflow Studio | Automatisations | Fait : les enchaînements se dessinent et se lancent |
| Extension Center | Catalogue et SDK | Fait (5.6) |
| Collaboration | Équipes et partage | Fait : par Git, et par un serveur à vous |
| Delivery Center | Releases et déploiements | Fait : versions, fichiers signés, paquets, déploiements |
| Observability | Métriques, traces et journaux | En partie : les journaux et les mesures |
| Mobile Companion | Suivi et validations sur téléphone | En partie : la console du serveur, ajoutée à l'écran d'accueil ; pas d'application dans un magasin |
| Web Console | Administration et collaboration | Fait : servie par `vyron-server` |

### La fonctionnalité phare : VYRON Project Universe
Une représentation interactive de tout un projet : fichiers et modules, classes et fonctions, dépendances internes et externes, flux de données, liens entre tests et code, historique, problèmes de sécurité, points de performance, agents au travail, workflows et artefacts. On clique sur un élément : son code, son histoire, ses tests, ses dépendances. Et l'on peut demander : **« Si je modifie cette fonction, qu'est-ce qui risque de casser ? »**

*Aujourd'hui* : Project Graph (`vyron-tools`, calculé par `vyron-understand`) dessine les **fichiers** et leurs liens, dit pour chacun ce qu'il utilise et ce qui l'utilise, et l'ouvre. Depuis le 27/12/2026 (P2-04), il connaît aussi les fonctions et les types : [qui utilise quoi, et quel test l'essaie](code-graph.md). Depuis P2-19, il montre aussi les problèmes de sécurité et les agents au travail, et l'IA répond sur ce que vous regardez en citant ses éléments. Depuis P3-21, il montre les points lents, ce qui construit ou essaie chaque élément, et les fichiers qui en sortent. Les flux de données ne sont calculés nulle part.

## 3. Les règles qui ne bougent pas
### Les décisions verrouillées
| Sujet | Décision |
|---|---|
| Langage | Depuis le 24/12/2026, à votre demande, cinq langages : Rust, Rythme, Go, Python et Shell. Chaque nouvelle partie prend celui qui la rend plus rapide à écrire et plus précise. Rust : l'application et son moteur. Rythme : le site et les extensions du logiciel, avec un seul interpréteur livré dans VYRON (0,8 Mo) et préparé seulement si l'une d'elles sert ; puis les nouveaux outils où il est plus court et plus précis. Go : les services et les programmes en ligne de commande à côté de l'application (le serveur facultatif et les exécuteurs distants de la phase 6 restent « Rust ou Go, à choisir avec le premier usage réel »). Python : les mesures, les scripts qui calculent et les outils autour des modèles. Shell : les petits enchaînements de commandes, l'installation et la publication. Rien n'est réécrit, et le premier fichier d'un langage arrive avec ses contrôles dans la CI. VYRON accepte tous les langages et outils des projets qu'on y ouvre |
| Interface desktop | egui / eframe / wgpu |
| Architecture | Un seul espace Cargo, modulaire, en cinq couches |
| Plateforme et distribution | Desktop + Web + Mobile + Server ; le desktop pour Windows, macOS et Linux |
| IA et agents | Hybride et multi-fournisseurs ; agents internes, et externes par un protocole |
| Extensions | Wasmtime (un bac à sable) |
| Stockage local et confidentialité | SQLite + fichiers ; local-first : tout marche d'abord sur l'ordinateur |
| Collaboration et déploiement | Serveur facultatif ; intégrations facultatives |
| Réseau et exécution | REST + WebSocket + protocoles spécialisés ; exécution locale et distante |
| Sécurité | Permissions et capacités |

### Les règles de dépendance
1. Le socle ne dépend jamais des interfaces.
2. Les services utilisent des contrats, pas les implémentations des interfaces.
3. Les extensions passent par le SDK et les capacités déclarées.
4. Les agents ne contournent jamais les permissions.
5. La collaboration n'est jamais obligatoire pour utiliser l'éditeur.
6. Le serveur n'est jamais une dépendance obligatoire de l'application desktop.
7. `vyron-ui` reste l'assemblage graphique : les services de la plateforme n'y entrent pas.

*Déjà tenu* : un test (`crates/vyron-core/tests/layers.rs`) lit le schéma de [l'architecture cible](../architecture-cible.md) et refuse tout lien qui remonte. Il n'a aucune exception.

### Les règles de l'IA, à tous les niveaux
**Le niveau d'autonomie ne peut jamais augmenter les permissions réelles.** Même au niveau 5 :

| Règle | Aujourd'hui |
|---|---|
| Pas d'accès aux secrets sans autorisation | Tenu : tout ce qui part vers un modèle passe par une seule porte, qui masque les secrets reconnus et laisse les fichiers privés ([la règle](../ai/permissions.md)). Un agent externe lit sa copie telle quelle |
| Pas de publication sans validation | Tenu : l'agent n'a aucun outil pour publier, et chaque commande demande votre accord |
| Pas de suppression irréversible sans validation | Tenu : une copie est gardée trente jours ; sans copie possible, ou pour un fichier privé, l'agent demande. Une commande que vous acceptez peut effacer ailleurs |
| Pas d'exécution de code non approuvé dans l'espace de travail principal | Tenu pour une mission dans une copie, derrière [un mur](../security/sandboxing.md) sous Linux et macOS. *Dans le projet*, chaque commande est approuvée et s'y exécute |
| Pas de modification silencieuse des workflows de sécurité | Tenu : écrire un fichier d'une CI connue de VYRON, ou un fichier qu'elle lance, attend votre accord |
| Toute action est journalisée | Tenu pour l'IA depuis le 27/12/2026 : [le journal de l'IA](storage-architecture.md) |

### Les cinq pièges à éviter
Trop de crates. Trop de dépendances : le desktop reste un seul programme bien découpé, seul le serveur peut être déployé à part. Une IA incontrôlable. Une collaboration trop précoce : d'abord les contrats, les événements et ce qui les conserve. Une réécriture de l'éditeur.

## 4. Les crates
Les crates et leur rôle sont la base officielle. Leur liste, leur couche et leur taille sont dans [l'architecture cible](../architecture-cible.md) et [la page des chiffres](../chiffres.md). Rien n'est déplacé pour suivre le nouveau plan.

**Neuf sont proposées. Une crate n'est créée que le jour où un premier usage réel la justifie**, dans le point de la feuille de route qui livre cet usage. Elle reçoit alors sa place dans le schéma des couches, sans quoi le test échoue.

| Crate | Rôle | Elle est créée quand… | Couche | Point |
|---|---|---|---|---|
| `vyron-platform-core` | Contrats communs : identités, espaces de travail, projets, ressources, capacités, événements, versions d'API | plusieurs crates ont besoin de la même identité de projet | socle | P1-02 |
| `vyron-event-bus` | Événements typés : abonnement, diffusion, annulation, rejeu contrôlé, observabilité | un même fait doit être appris par plusieurs domaines qui ne se connaissent pas | socle | P1-03 |
| `vyron-workflow` | Moteur de workflows : tâches, dépendances, conditions, reprises, temporisations, et exécution déterministe (même départ, même résultat) lorsque possible | un vrai enchaînement, décrit dans un fichier, s'exécute de bout en bout | services | P3-01 |
| `vyron-artifacts` | Stockage, versions, empreintes, provenance et vérification des artefacts | un workflow produit un fichier qu'il faut garder et pouvoir vérifier | services | P3-16, P3-17 |
| `vyron-identity` | Comptes, sessions, rôles, permissions, appareils, clés, authentification | VYRON doit reconnaître une personne lui-même, sans passer par un site Git | services | phase 5 |
| `vyron-sync` | Synchronisation des projets, des préférences autorisées, des annotations et des espaces de travail ; résolution des conflits | une donnée que Git ne transporte pas doit se retrouver sur deux appareils | services | phase 5 |
| `vyron-collaboration` | Présence, commentaires, revues, partage de contexte, sessions | deux personnes partagent quelque chose que Git ou le site Git ne porte pas | services | phase 5 |
| `vyron-server` | Serveur auto-hébergeable, en Rust ou en Go (à choisir avec le premier usage réel) : API, WebSocket, sessions, services collaboratifs | un service doit continuer quand aucun VYRON n'est ouvert | assemblage (un second programme, à côté de `vyron-app`, qui ne dépend jamais de lui) | phase 6 |
| `vyron-observability` | Métriques, traces, journaux structurés, diagnostics, rapports de fonctionnement | un deuxième programme (serveur, exécuteur distant) doit rendre les mêmes comptes que le premier ; d'ici là, les journaux de `vyron-app` suffisent | socle | phase 6 |

*Aujourd'hui (30/12/2026)* : six existent, chacune née de son premier usage : `vyron-platform-core`, `vyron-event-bus`, `vyron-workflow`, `vyron-artifacts`, `vyron-collaboration` et `vyron-server`. `vyron-identity` et `vyron-sync` n'ont pas eu lieu d'être : les comptes et la synchronisation sont dans `vyron-server` et `vyron-collaboration`. `vyron-observability` attend toujours son besoin. `vyron-worker`, l'exécuteur, s'y ajoute.

Une dixième, `vyron-forge` (services), vient des projets en ligne que vous avez demandés, pas de ce document. Elle naît avec la liste de vos dépôts sur GitHub, GitLab et Gitea (P0-17).

### Les identités et les événements
Identités visées : `WorkspaceId`, `ProjectId`, `UserId`, `SessionId`, `TaskId`, `AgentId`, `ExtensionId`, `ArtifactId` ; et les contrats `Permission`, `Capability`, `PlatformEvent`. Elles sont typées et générées de façon sûre, et **connaître un identifiant ne donne jamais un droit**.

Un événement porte un identifiant unique, la version de son schéma, sa date, un identifiant de corrélation (le numéro commun à tout ce qui découle d'une même action), son origine, sa portée et un contenu typé. Ceux que l'on conserve restent lisibles par les versions suivantes.

*Aujourd'hui* : les identités existent là où elles servent : le projet, le document, l'exécution, l'artefact, la personne, l'appareil, l'équipe, l'espace partagé et le travail donné à un exécuteur (`vyron-platform-core`). Les événements sont typés ([le bus](event-system.md)) ; ceux du serveur, qui se conservent, ont un numéro et une date. Il n'y a pas d'identifiant de corrélation. Voir [l'architecture de la plateforme](platform-architecture.md).

## 5. Les moteurs
*Fait*, *en partie* ou *rien* : l'état dans le code aujourd'hui.

### 5.1 Intelligence Engine — le cœur stratégique
| Demandé | État | Ce qui existe, et où |
|---|---|---|
| Analyse de l'ensemble du dépôt | Fait | Santé, points chauds, carte du savoir : `vyron-understand` |
| Compréhension des symboles et des dépendances | Fait | Un seul index des noms et de leurs liens (`vyron-understand`), et les serveurs de langage |
| Recherche sémantique multilingue | Fait | Recherche par le sens (`vyron-agent`), sur tout le projet, jusqu'à 100 000 extraits ; les langues dépendent du modèle choisi |
| Analyse de l'historique Git | Fait | `vyron-understand`, `vyron-security`, Code Timeline (`vyron-tools`) |
| Mémoire persistante par projet | Fait | Notes, décisions et tâches, avec leur histoire, partagées par Git ou par le serveur ; les conversations avec l'IA restent sur l'ordinateur |
| Détection des problèmes architecturaux | Fait | Imports en cercle, fichiers qui font plusieurs choses, liens à couper entre les parties, et les règles que le projet se donne |
| Analyse des changements avant validation | Fait | « Comprendre ce changement » : `vyron-understand` |
| Régressions potentielles | Fait | Ce qu'un changement peut casser, les tests des fichiers touchés, avant et après |
| Suggestions de refactorisation | Fait | À la demande sur une sélection, et une architecture plus simple proposée pour tout le projet |
| Explications avec fichiers et lignes | Fait | L'assistant cite les lignes, et VYRON vérifie qu'elles existent |
| Comparaison entre plusieurs architectures | Fait | Le projet comparé à une version, une branche ou un commit, et à ce que donneraient les changements proposés |
| Graphe de connaissances | Fait | Project Universe : fichiers, fonctions, tests, sécurité, agents et enchaînements |

**Le Context Builder**, composant essentiel, construit pour chaque demande un contexte minimal et pertinent au lieu d'envoyer tout le dépôt. Il gère la pertinence des extraits, la fraîcheur de l'index, les doublons, la limite de tokens (l'unité que comptent les modèles), les secrets et données privées, et la traçabilité des informations utilisées. *Aujourd'hui* : fait, dans `vyron-agent` ; tout ce qui part vers un modèle passe par la même porte, qui masque les secrets ([le contexte](../ai/context-engine.md)).

### 5.2 AI Hybrid Agent
| Niveau | Ce que l'IA peut faire | État |
|---|---|---|
| 1 — Advisory (lecture) | Analyser, expliquer, recommander ; ne rien modifier | Fait |
| 2 — Assisted (validation) | Préparer, montrer les différences, attendre | Fait : « Relire d'abord », `vyron-agent` |
| 3 — Supervised (autonomie encadrée) | Modifier et tester dans un périmètre autorisé ; les actions sensibles restent soumises à validation | Fait : dans les dossiers que vous désignez |
| 4 — Autonomous (autonomie contrôlée) | Planifier, coder, tester, corriger dans un environnement isolé, avec un budget | Fait sous Linux et macOS : dans une copie, derrière un mur |
| 5 — Orchestrated (plusieurs agents) | Plusieurs agents spécialisés collaborent : architecture, développement, tests, sécurité, documentation | Fait : VYRON propose l'équipe d'après la demande, vous l'acceptez ou la changez |

| Agent spécialisé | Sa mission |
|---|---|
| Architect | Concevoir et vérifier l'architecture |
| Developer | Écrire et modifier le code |
| Test | Créer et exécuter les tests |
| Debug | Diagnostiquer les erreurs |
| Security | Détecter les vulnérabilités |
| Performance | Optimiser les performances |
| Documentation | Maintenir la documentation |
| Review | Examiner les changements |
| Release | Préparer les versions |

Un **orchestrateur** distribue les missions, évite que deux agents écrivent au même endroit et exige des preuves avant de dire « terminé ». *Aujourd'hui* : les neuf existent, plusieurs travaillent à la fois sans écrire au même endroit, et « terminé » demande une preuve ([les agents](../ai/multi-agent-system.md)). Des agents faits par d'autres travaillent aussi dans une copie ([ceux essayés](../ai/external-agents.md)).

**Une mission** a un objectif, un contexte, un niveau d'autonomie, des budgets (tokens, temps, exécution), une liste d'outils autorisés, une limite de modifications, une politique d'approbation et un rapport final avec preuves. *Aujourd'hui* : tout cela ([les niveaux et les budgets](../ai/autonomy-levels.md)).

**Le cycle** : demande → comprendre → planifier → vérifier les permissions → environnement d'exécution → modifications → tests et sécurité → revue → accord humain si nécessaire → appliquer → résultat vérifié.

### 5.3 Engineering Engine
Il peut s'appuyer sur des outils externes, en gardant ses propres contrats Rust.

| Demandé | État | Ce qui existe, et où |
|---|---|---|
| Détection des langages | Fait | Une seule détection, pour quinze langages ou outils et les sous-projets (`vyron-filesystem`) |
| Gestion des toolchains (compilateurs et leurs versions) | Fait | VYRON dit quelle version de Rust, Node, Python ou Go le projet demande et laquelle est là, et propose de l'installer, après votre accord (P3-09) |
| Compilation incrémentale, builds parallèles, profils Debug et Release | En partie | Ce que font Cargo, npm ou Go ; VYRON n'ajoute que le choix du profil, pour Rust |
| Tests unitaires, d'intégration et de bout en bout | Fait | Test Radar : une vingtaine d'outils, Playwright compris, avec l'historique, les lignes essayées et l'image de l'écran au moment d'un échec |
| Débogage | Fait | Rust, C, C++, Python, Go, Rythme, JavaScript et TypeScript : `vyron-dap` ; les tests aussi pour Rust, Python, Go, JavaScript et TypeScript |
| Profiling processeur et mémoire | En partie | Performance Observatory mesure un programme entier, et dit quelle fonction prend le temps ou garde la mémoire (P3-15) : Rust, C et C++, avec samply et heaptrack ; la mémoire sous Linux seulement |
| Performances, comparaison entre builds, régressions | Fait | Build Center garde soixante constructions et compare chacune à la précédente ; Observatory garde ses mesures avec l'état du code et signale ce qui a ralenti (P3-14) |
| Gestion des artefacts | Fait | `vyron-artifacts` : versions gardées, comparées, vérifiées et nettoyées (P3-16), refaites à partir de leur commit (P3-17) |

### 5.4 Workflow Engine
Un workflow est un enchaînement d'étapes : format, analyse, sécurité, tests, construction, vérification, accord, publication. Il est décrit dans un fichier versionné (par exemple `vyron.workflow.toml`), vérifié strictement avant d'être lancé. Il a un identifiant, une version, un graphe sans boucle non autorisée, des permissions, un état conservé et des résultats vérifiables.

Demandé aussi : éditeur visuel, déclenchement manuel ou automatique, conditions, branches, tâches parallèles, cache, reprise, annulation, historique, variables et secrets protégés, connecteurs, exécution locale ou distante.

*Aujourd'hui* : fait (`vyron-workflow`). `vyron.workflow.toml` est vérifié en entier avant de partir ; ses étapes avancent ensemble quand elles ne s'attendent pas, avec conditions, délais et nouveaux essais, jusqu'au premier échec : [les enchaînements](../platform/workflow-engine.md). La reprise, l'historique, les clés protégées et le départ automatique existent aussi, ici ou sur [un exécuteur de l'équipe](../platform/server.md#les-exécuteurs). Les tâches de `.vyron/tasks.toml` se lancent aussi une par une dans un terminal (`vyron-filesystem`) ; Visual Pipeline (`vyron-tools`) dessine les CI de GitHub, GitLab, Forgejo et Gitea, en lecture seule.

### 5.5 Collaboration Platform
Comptes et équipes, espaces partagés, présence en temps réel, commentaires, revue de code, discussions liées aux changements, partage des tâches, notifications, historique des décisions, permissions par projet, synchronisation entre appareils, sessions partagées. La synchronisation se fait par événements et opérations versionnées, **sans fusion automatique généralisée dès le départ** ; chaque type de fichier garde sa stratégie.

*Aujourd'hui* : tout cela existe, par Git pour qui n'a pas de serveur, et par `vyron-server` pour qui le veut : équipes et droits, présence, notes, tâches et leur histoire, demandes de fusion, fichiers fabriqués ([travailler à plusieurs](../platform/collaboration.md)). Reste à l'éprouver avec une vraie équipe.

### 5.6 Extension Platform
| Demandé | État (`vyron-extensions`, `vyron-extension-sdk`) |
|---|---|
| SDK Rust, extensions en Rythme sans rien à construire, WebAssembly, API versionnée, permissions déclarées, bac à sable, limites de calcul et de mémoire, compatibilité | Fait (API 1.9) ; le SDK n'est pas encore publié pour d'autres que vous |
| Catalogue signé | Fait ; d'autres auteurs proposent, vous acceptez, et chacun peut tenir le sien |
| Signature par l'auteur, dépendances entre extensions | Fait |
| Mises à jour | Fait |
| API de commandes | Fait |
| API d'événements, d'interface, de stockage isolé, de workflows | Fait |

Trois catégories sont visées : extensions **UI** (panneaux, outils, thèmes), **Engine** (analyseurs, compilateurs, validateurs) et **Platform** (automatisation, collaboration, intégrations). Aucune n'accède au système sans capacité accordée.

### 5.7 Delivery Engine
| Demandé | État | Ce qui existe, et où |
|---|---|---|
| Gestion des versions | Fait | Le numéro, les notes, l'étiquette et la page de la version, après un oui |
| SBOM (la liste des composants d'un logiciel) | Fait | Export de `vyron-deps` : tous les composants, leurs licences et qui apporte quoi |
| Vérification des dépendances | En partie | Versions et failles connues pour Cargo, npm, PyPI et Go ; les paquets de Rythme sont listés, sans contrôle : aucune base publique ne connaît leurs failles |
| Signatures | Fait | Les mises à jour de VYRON ; et les fichiers de vos versions, avec votre clé SSH ou OpenPGP |
| Provenance, releases, publication, déploiements et leur historique, retour en arrière | Fait | Provenance, fichiers et paquets d'une version, déploiements avec leur historique et leur retour en arrière ; pas encore essayé sur de vrais comptes |

## 6. Les interfaces
Le **desktop** reste le cœur, utilisable hors ligne. Trois interfaces, les mêmes modèles métier, les mêmes règles d'autorisation : aucune ne réimplémente la logique de VYRON.

- **VYRON Desktop** (Windows, macOS, Linux) : fait, sans version publiée à ce jour.
- **VYRON Web** (navigateur : projets, pipelines, résultats, collaboration, extensions) : en partie, la console de `vyron-server` ; ni extensions, ni édition.
- **VYRON Companion** (iOS et Android : notifications, validation des agents, suivi, revues, tâches) : la même console, sur l'écran d'accueil d'un téléphone ; pas d'application dans un magasin.

Une API locale et distante, versionnée, est servie par un **serveur d'espace de travail distinct du moteur graphique**. egui n'est pas imposé au web ni au mobile. À prévoir et à tester sur chaque système : fichiers, permissions, terminaux, processus, chemins, certificats, installateurs.

## 7. Stockage, réseau, sécurité
### Stockage
| Données | Stockage visé | Aujourd'hui |
|---|---|---|
| Préférences | TOML | Fait (`vyron-settings`) |
| État structuré local | SQLite | Des fichiers TOML et JSON ; SQLite sera un ajout, pour les données nouvelles d'abord |
| Cache sémantique | Index local versionné | Fichiers JSON, sans numéro de version |
| Documents | Système de fichiers | Fait |
| Historique | Git et journal VYRON | Fait, pour vos actions et pour celles de l'agent |
| Artefacts | Stockage adressé par contenu (rangé d'après son empreinte) | Oui, `artifacts/` ici, et sur le serveur d'une équipe |
| Sessions | Base locale, serveur facultatif | Fichiers locaux |
| Secrets | Trousseau du système | Fait ; un fichier lisible par vous seul sert de secours |

La synchronisation est toujours explicite. Les données locales sensibles ne sont **jamais** synchronisées par défaut.

### Communication
REST pour la gestion, WebSocket pour la présence et le temps réel : faits, avec `vyron-server`. LSP (serveurs de langage) et DAP (débogueurs) : faits. ACP (agents externes) : fait. TLS avec vérification des certificats : fait, dans `vyron-net`, seul client web de VYRON. Protocoles internes versionnés : [les contrats](api-contracts.md). Identifiants de corrélation : aucun. Le transport n'est jamais mêlé au métier.

### Sécurité : les exigences non négociables
| Domaine | Exigence | Aujourd'hui |
|---|---|---|
| Isolation | Bacs à sable pour agents et extensions | Extensions : fait. Agents : une copie du projet, et un mur sous Linux et macOS |
| Secrets | Masquage et stockage sécurisé | Fait |
| Authentification | Sessions courtes et révocables | Fait, sur le serveur : une clé par appareil, douze heures |
| Autorisation | Rôles (RBAC) et capacités | Une seule règle pour l'agent, les agents externes et les outils ; des rôles sur le serveur |
| Réseau | TLS, validation des certificats | Fait |
| Builds | Environnements isolés | Sous Linux et macOS, à la demande d'une étape |
| Extensions | Wasmtime et quotas | Fait |
| Intégrité | Signatures et empreintes | Fait : mises à jour, catalogue, extensions, fichiers fabriqués |
| Audit | Journal immuable des décisions sensibles | En partie : [le journal de l'IA](storage-architecture.md), où une modification se voit ; voir le point 15 de la section 13 |
| Récupération | Instantanés et sauvegardes | Fait : le texte non enregistré, l'état de l'application, ce que l'agent change |
| Confidentialité | Local-first, synchronisation choisie | Fait : aucun compte n'est demandé, et rien ne se partage sans un geste |

S'y ajoutent un modèle de menaces tenu dans le dépôt et des tests de sécurité automatiques par domaine.

## 8. Le socle technique
Rust 2024, egui / eframe, wgpu, Serde, TOML, Wasmtime, `vyron-net`, rustls avec la vérification du système, `tracing`, `cargo test` et `proptest`, le site en Rythme + Facile, GitHub Actions : tout est en place. Tokio s'emploiera « là où nécessaire » : le code de VYRON ne l'emploie pas directement ; il est déjà présent par le pilote PostgreSQL, et servira au serveur. On ne multiplie pas les frameworks.

## 9. Les objectifs de vitesse
Des objectifs, pas des résultats. Ils se mesurent sur du matériel de référence et des projets de taille définie ; pour les gros dépôts, le premier indexage est compté à part.

| Opération | Objectif (P95) | Ce qui est mesuré aujourd'hui |
|---|---|---|
| Afficher une interface déjà chargée | moins de 16 ms | 3,9 à 7,2 ms sur des fichiers ordinaires : temps de processeur de VYRON, sans le dessin à l'écran |
| Réponse visuelle à une frappe | moins de 50 ms | 19,9 ms |
| Palette de commandes | moins de 100 ms | 63,9 ms |
| Recherche indexée locale | moins de 250 ms | 79,7 ms pour un fichier par son nom ; il n'y a pas d'index du texte |
| Ouvrir un petit projet déjà indexé | moins de 2 s | 368 ms |
| Naviguer dans un graphe de projet | moins de 100 ms | 50,8 ms |
| Reprendre une session locale | moins de 3 s | 216 ms |

Les délais sont ceux de 95 fois sur 100, mesurés chez GitHub le 27/12/2026 : [sur quoi, et comment](../quality/performance-targets.md). Le premier vient de `site/mesures.json`.

## 10. La qualité
**Six niveaux de tests** : unitaires (L1), entre crates (L2), contrats (L3), interface et parcours (L4), sécurité et isolation (L5), charge, endurance et récupération (L6). La suite tourne sous Linux, Windows et macOS. Pas de pourcentage global artificiel : des objectifs par domaine, sur les comportements critiques. [La stratégie de tests](../quality/test-strategy.md) nomme les tests qui prouvent chacun, et ce qui manque.

**Les essais que vous demandez**, et le point de la feuille de route qui les écrit :

| Domaine | Essais |
|---|---|
| IA | Permission non accordée refusée : P1-07, P2-08 · secrets détectés dans ce qui part : P0-03 · mission annulée : P2-07 · panne d'un agent : P0-10, P2-18 · conflits entre agents : P2-18 · modifications vérifiées : P2-13 · résultats reproductibles quand les conditions le permettent : P2-02 |
| Workflows | Dépendances en cercle : P3-01 · reprise après interruption : P3-03 · annulation, exécutions parallèles, échec d'une étape : P3-02 · artefacts vérifiés : P3-16 · refaits à partir de leur commit : P3-17 · secrets protégés : P3-04 |
| Collaboration | Conflits de synchronisation, déconnexion, reconnexion, permissions retirées, accès simultanés, cohérence des événements, isolation entre équipes : phase 5 |
| Extensions | Extension malformée, trop de mémoire, trop de calcul, permission interdite, signature invalide, versions incompatibles : existent déjà (`vyron-extensions`) |
| Récupération | Arrêt brutal, texte non enregistré : existent déjà (`vyron-ui`) · base locale abîmée : le journal de l'IA (`vyron-journal`) · espace de travail restauré : P0-06 · reprise d'un workflow : P3-03 · index réparé : P2-03 |

**Pour publier** : aucune vulnérabilité critique ou élevée non traitée ; aucun secret dans les journaux ou les demandes à l'IA ; aucun contournement des permissions ; un test de non-régression par correction ; une construction reproductible dans des limites écrites ; des installateurs signés (voir la section 13) ; des mises à jour vérifiées cryptographiquement ; aucun échec présenté comme un succès ; les limites connues, écrites.

## 11. Les trois éditions
**VYRON Desktop**, le produit principal : IDE complet, IA et agents, outils, extensions, workflows locaux, hors ligne. **VYRON Platform** : serveur auto-hébergeable, équipes et comptes, collaboration, synchronisation, pipelines et exécuteurs, artefacts. **VYRON Companion** : iOS et Android, notifications, suivi des projets et des workflows, approbation des agents, revues.

Elles partagent un seul socle logiciel. Le gratuit, les services hébergés éventuels et l'auto-hébergé restent séparés. **Aucun abonnement n'est obligatoire pour les fonctions locales.**

## 12. Hors du périmètre
- **HOSTRIX et RUNIX** : VYRON en reste indépendant. Des intégrations facultatives sont possibles, jamais une dépendance. *Tenu : HOSTRIX n'est qu'un modèle de déploiement parmi huit, un texte que l'on choisit ; RUNIX n'apparaît nulle part.*
- Réécrire l'éditeur, refaire les studios pour les faire entrer dans la nouvelle architecture, ou découper le desktop en petits services séparés.
- Une fusion en temps réel généralisée dès le départ.
- Des dates : les phases sont des jalons, pas des promesses.

## 13. Ce qui a été corrigé en vérifiant
Votre document est gardé tel que vous l'avez décidé. Le code du 23/12/2026 le contredisait sur quelques faits. La suite a été faite depuis pour beaucoup d'entre eux : [la feuille de route](../feuille-de-route-4.0.md) dit lesquels.

1. **« VYRON 3.0 » devient la 4.0.** Une feuille de route 3.0 est en cours et vous demandez de ne pas la remplacer trop tôt : la phase 0 la termine, sauf le travail par SSH, fait en fin de phase 1 ; les phases 1 à 9 sont la 4.0.
2. **Neuf domaines, pas huit** : le texte en annonce huit et en liste neuf.
3. **SQLite n'est pas « conservé »** : VYRON ne s'en sert que pour ouvrir *vos* bases dans Database Studio. Pour ses propres données, c'est un ajout, avec un passage à prévoir sans perte.
4. **La protection des secrets et le mode restreint ont des trous**, alors qu'ils étaient comptés comme acquis. L'agent, Test Radar, Performance Observatory, Build Flow, les carnets de calcul, Game Studio et Model Studio ne vérifient pas si le dossier est approuvé ; et approuver un grand dossier approuve tout ce qu'il contient. C'est corrigé en premier, en phase 0.
5. **Le test des dépendances existe déjà**, et le critère de sortie de la phase 1 (« sans dépendances circulaires ») est déjà vrai. Il est gardé, avec une preuve de plus.
6. **La recherche dans le projet n'a pas d'index** : chaque recherche relit tous les fichiers.
7. **Aucun installateur n'est signé** par Apple ou Microsoft : vous l'aviez écarté le 13/12/2026. Votre document le redemande, la question vous est donc reposée.
8. **Une bonne part de la phase 4 est faite** : SDK, API 1.3, extensions en Rust ou en Rythme, permissions, catalogue signé.
9. **Priorités et phases ne disent pas la même chose** pour plusieurs crates. Les phases l'emportent.
10. **Deux travaux ouverts manquaient** : le travail sur une autre machine par SSH et les projets en ligne. Ils ont leur place dans la feuille de route.
11. **Deux phases demandent ce qui n'arrive qu'en phase 6** : les pipelines distants (phase 3) et les comptes (phase 5). Pour les pipelines, la feuille de route suit d'abord ceux des sites Git. Pour les comptes, elle propose un autre découpage, à confirmer (décision 11).
12. **Votre numéro D-02** désigne déjà le travail par SSH dans la 3.0 : vos quinze travaux ont donc de nouveaux codes, avec un tableau de correspondance.
13. **Le site dit que « iOS et Android ne sont pas prévus »** : cette phrase changera quand vous confirmerez la phase 7.
14. **Project Universe n'a pas de phase** dans votre document, alors qu'il doit être la signature de VYRON. La feuille de route le place étape par étape, de la phase 2 à la phase 9.
15. **Un journal « immuable » ne peut pas l'être tout à fait sur votre propre ordinateur** : on peut garantir qu'une modification se voit, pas qu'elle soit impossible. La décision 6 vous demande si cela vous convient.

Les autres chiffres cités (33 crates, 240 938 lignes de Rust, 1 587 fonctions de test, 387 commandes) sont exacts pour le commit `032912a` ; [la page des chiffres](../chiffres.md) porte par erreur le numéro du commit précédent, `c133658`.

**Le rangement des documents.** Votre plan de rangement de `docs/` est retenu pour les documents **nouveaux**. Chacun est écrit avec le travail qu'il décrit, porte sa date et son statut, et n'écrase jamais un ancien. Les documents existants ne bougent pas : un test de la CI lit `docs/architecture-cible.md` à cette adresse. Deux exceptions pour les nouveaux : la feuille de route 4.0 reste dans `docs/`, à côté des précédentes, et cette page s'appelle `vision-plateforme.md`, car « 3.0 » désigne déjà autre chose. Votre liste de documents, avec le point qui écrit chacun, est dans la feuille de route.
