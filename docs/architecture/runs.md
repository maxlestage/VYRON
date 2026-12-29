# VYRON — lancer un programme, et savoir comment il a fini

*P1-06 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 27/12/2026. Le code : `crates/vyron-core/src/process/run.rs` (un lancement) et `runs.rs` (ce qui tourne en même temps).*

## Ce que cela change
Avant, chaque outil lançait ses programmes à sa façon : une fenêtre pouvait rester sur « en cours » pour toujours, et des tests coupés passaient pour réussis. Maintenant, un lancement finit toujours, et dit comment.

## Un lancement
On donne à `process::run` un ordre (`Order`) : la commande, le dossier, la limite de temps, les variables ajoutées ou retirées. Elle travaille sur le fil de qui l'appelle et rend un `Done`, qu'elle seule peut fabriquer : son numéro (`TaskId`), son départ, sa durée et sa fin.

| Fin (`Ended`) | Ce que cela veut dire |
|---|---|
| `Succeeded` | fini de lui-même, avec le code 0 : le seul endroit d'où vient une réussite |
| `Failed` | fini de lui-même, avec un autre code, ou par un signal, qui n'en a pas |
| `Stopped` | on lui a demandé de s'arrêter |
| `TimedOut` | sa limite de temps est venue ; elle se compte depuis son vrai départ |
| `NotStarted` | rien n'a tourné, avec la raison |
| `Lost` | le système l'a perdu de vue : c'est fini, et personne ne sait comment |

- **La confiance se demande avant, sur le fil de la fenêtre**, là où elle est gardée. `Order::may` la redemande juste avant le départ : une attente a pu passer entre les deux.
- **Le `TaskId` nomme un essai et ne donne aucun droit.**
- **Les variables d'un ordre peuvent porter un secret** : elles ne sont ni montrées, ni notées.
- **Le `PATH` est élargi à la fin** : ouvert depuis un menu ou le Dock, VYRON trouve quand même Cargo.
- **Une longue sortie garde son début et sa fin**, et ce qui manque est compté.

## Arrêter un programme et ce qu'il a lancé
| | Arrêté | Échappe |
|---|---|---|
| Linux, macOS | son groupe, et tous ses descendants dont la suite de parents est vivante | un programme parti dans sa propre session, et dont le parent a déjà fini |
| Windows | les descendants dont le parent est vivant | un programme dont le parent a déjà fini |
| VYRON tué par le système | rien | tout |

Les textes disent donc « arrêté », jamais « il ne reste rien ». Tout tenir demande une dépendance de plus : c'est P3-02.

## Ce qui tourne en même temps
`Runs` tient la liste de ce qui tourne dans les projets. La fenêtre en a une seule, et la prête aux outils (`Host::runs`) et à l'agent.

- **Ce que vous lancez part tout de suite** (`enter`).
- **Une commande de l'agent attend son tour** (`in_turn`) tant que quelque chose tourne dans le même dossier, au-dessus ou au-dessous. L'agent demande d'abord votre accord, attend ensuite, et ne copie les fichiers à protéger qu'après l'attente. Au bout de cinq minutes, il part quand même ; le modèle apprend combien de temps il a attendu et pour qui, jamais la commande.
- **Une mesure sait ce qui a tourné à côté d'elle** (`Place::beside`) : elle le dit, et ne se compare plus.
- **La place se rend toute seule**, même après une erreur.
- **Un dossier qui s'en va arrête ce qui y tourne** (`stop_in`) : un dossier refusé, un espace de travail supprimé. Cette suppression attend la fin (`wait_stopped`), car Windows garde le dossier d'un programme en cours.

## Un court passage dans un autre projet
Un [enchaînement](../platform/workflow-engine.md), une construction de Build Center, et ce que mesurent Performance Observatory et Build Flow, continuent quand vous ouvrez un autre projet, et restent au leur. La fenêtre en décide (`Host::goes_on`) : **non** si vous fermez le dossier, s'il n'est plus approuvé, ou si le projet est en ligne, car sa copie peut être retirée.

- La barre du bas le dit au départ, puis à la fin, avec le nom du projet. Dans l'autre projet, la fenêtre de l'outil garde une ligne et un bouton *Arrêter* : un programme qui tourne n'est jamais hors de vue.
- Au retour, vous le retrouvez en cours, ou avec son résultat.
- **Trente minutes au plus** loin de son projet (`measured::AWAY`) : un serveur observé tournerait sinon pour toujours. L'arrêt est dit, et redit au retour.
- Test Radar s'arrête toujours avec son projet, et garde les tests arrêtés.

## Dans le conteneur du projet
Un projet peut décrire son environnement dans `.devcontainer/devcontainer.json`. `vyron-container` le démarre avec Docker, ou Podman là où Docker n'est pas ; une fois rejoint, il est dans une liste (`Rooms`), prêtée aux outils par `Host::rooms`.

- **Rien ne démarre sans un clic**, après que la fenêtre a montré chaque demande faite à l'ordinateur. Une commande du projet y passe alors par `process::run`, comme ici.
- **Un ordre sans commande** lance `through` tel quel, sans shell : `docker` et ses mots ne sont jamais recollés dans une ligne.
- **Aucune valeur n'est dans les mots** : `docker` reçoit les variables qui peuvent porter un secret par son environnement, et la ligne n'a que leur nom.
- **Finir `docker exec` ne finit pas ce qu'il a lancé.** Chaque terminal porte donc une marque dans l'environnement du conteneur, et VYRON y arrête tout ce qui la porte.
- **Plusieurs conteneurs, avec Compose** : `docker compose config` réunit les fichiers, VYRON y lit ce qui est demandé, y ajoute ce que dit la description, et donne ce résultat à `docker compose up`. Ce qui démarre est donc ce qui a été lu. Ils portent un nom de groupe à VYRON : ceux que vous lancez vous-même pour ce projet ne sont pas touchés.
- Ce qui a été démarré pendant la séance s'arrête quand VYRON se ferme, sans l'attendre, sauf si le projet dit `"shutdownAction": "none"`.
- **Le moteur sait qu'on peut lancer ailleurs.** `Order.room` reçoit un `process::Room` : il dit comment y lancer la commande, traduit les chemins de là-bas dans ce qui revient, prête et rapporte un dossier, et finit ce qui reste. Test Radar, Build Center, les enchaînements et l'agent de VYRON s'en servent, sans rien savoir de Docker.
- **Une commande s'écrit pour l'endroit où elle part.** Ce qui la prépare (les tâches, les tests, la ligne *Exécuter* d'un fichier) lit le projet ici, mais le shell et les programmes sont ceux de là-bas. `process::written_for` le lui dit le temps de l'écrire : pas de chemin d'ici, pas de mots de Windows, et le `.venv` créé là-bas, reconnu à l'adresse écrite dans son `activate`.
- **L'agent le demande comme d'habitude** : la question dit que la commande part dans le conteneur. Le conteneur du projet n'a que le projet : pour une copie, `Room::of_copy` en fait un autre, de l'état où est le premier. Il a la copie à la place du projet, aucun autre dossier, aucun volume, aucun droit ajouté, et le même réseau. Il attend la fin de son entrée, que VYRON tient : il s'en va avec VYRON, même tué. Sans lui, les commandes restent sur l'ordinateur, derrière leur mur, et la mission le dit.
- **Rien n'y est mis à l'abri.** Un ordre qui demande un mur et un autre lieu est refusé, sans rien lancer.
- **Une étape dit où elle a été faite.** Le lieu compte dans son empreinte et dans l'origine de ce qu'elle garde ; un fichier fait là-bas n'est pas refait ici.
- **Le serveur de langage est celui du conteneur, s'il en a un** ; sinon celui de l'ordinateur, et la barre d'état le dit. `process::Sides` donne à chaque fichier son nom de l'autre côté, dans les deux sens ; le serveur et le débogueur s'en servent. Le source d'une bibliothèque de là-bas est apporté ici pour être lu, jamais changé, et s'en va avec la fenêtre.
- **Les outils ajoutés par la description** (*features*) viennent quand on démarre, jamais avant. Ce qu'ils demandent à l'ordinateur n'est connu qu'à ce moment : si c'est plus que la description, `Docker::start` s'arrête avant d'avoir rien fait et rend la liste, que la fenêtre montre. Leur `install.sh` ne tourne que dans la fabrication de l'image.
- **Le débogueur est celui du conteneur, ou aucun** : le programme y est compilé et lancé. S'il manque, la console donne la commande qui l'y installe ; VYRON ne revient pas de lui-même à celui de l'ordinateur. Les valeurs du programme restent telles qu'il les voit, avec les noms de là-bas.
- **Rien n'y est joint par le réseau.** Delve et Node ne se laissent parler que par une connexion, et la porte du conteneur reste fermée. Un petit programme démarré à côté d'eux, là-bas, fait passer ce qui se dit par l'entrée et la sortie de `docker exec` : `relay.go`, compilé avec le Go du projet, et une ligne pour Node.
- **Podman répond presque aux mêmes mots.** Ce qui diffère tient dans `engine.rs`. Lancé sans droits d'administrateur, il compte autrement les personnes du conteneur : `OfPodman` lui dit que celle qui y travaille est celle d'ici, sinon ce qu'elle écrit dans le projet n'appartiendrait à personne. Ceux qui partagent un réseau partagent aussi ce compte.
- **Un programme déjà lancé là-bas se débogue là-bas.** Un petit script lit `/proc` dans le conteneur et rend les programmes sous leurs numéros de là-bas ; ceux de l'ordinateur ne les répètent pas. Le débogueur est choisi selon le programme, comme ici, et le laisse en vie à la fin.
- **Ce qui y tourne est mesuré là-bas.** Cet ordinateur peut ne pas voir les programmes d'un conteneur. Un second ordre lit donc `/proc` là-bas, avec le shell et les programmes des plus petites images, et rend ce que prennent les programmes qui portent la marque du premier. Il finit de lui-même après eux. Les mesures gardées disent qu'elles viennent d'un conteneur : elles ne se comparent qu'entre elles. Le rapport d'une compilation écrit hors du projet est apporté, lu, puis effacé.
- **Pas encore dans le conteneur** : la mesure par fonction, qui demande d'y installer un autre programme, et les agents externes. La fenêtre le dit.

## Une seule fin
Quand un outil finit, il le dit par `Host::run_over` : tout le dossier est annoncé comme changé ([les événements](event-system.md)), et la barre du bas dit la fin, avec le nom du projet si un autre est affiché. Un arrêt demandé ne dit rien : vous le savez.

## Ce qui empêche un retour en arrière
- `one_way_to_run.rs` lit le code et refuse une commande lancée autrement. Il nomme les programmes avec lesquels on dialogue : débogueurs, serveurs de langage.
- `asks_before_running.rs` vérifie que chaque départ passe par la question de confiance.
- La règle, en relisant : `Ended` se lit sans cas « autre ». Une fin nouvelle demande alors sa réponse partout où on en lit une.

## Les tâches
Une tâche garde son terminal : vous voyez sa sortie, et vous pouvez lui répondre. Le shell est lancé avec la commande et finit avec elle ; son code dit la fin (`shells::to_run`, `Ended::with`).

| Shell | Lancé avec | Ce qu'il faut savoir |
|---|---|---|
| bash, zsh, fish | `-i -c` | vos alias et vos réglages sont là, comme avant |
| sh, dash, ksh | `-c` | |
| PowerShell | `-Command` | une commande intégrée qui échoue n'a pas de code : la fin est « Échec », sans numéro |
| cmd | `/S /C` | une seule ligne |
| les autres (Nushell, WSL, tcsh…) | la commande tapée dedans, comme avant | la fin n'est pas connue, et rien n'est affiché |

Quand une tâche de construction finit, son texte est lu dans le terminal et rangé dans Build Center (`built_in_terminal`) : l'écran ne lance rien de plus.

- **L'onglet** dit « Réussi », « Échec » ou « Arrêté » ; une bande donne le code et la durée. `Entrée` y ouvre un shell. La commande n'est plus dans l'historique du shell.
- **Un `Ctrl+C` donne « Arrêté »**, même avec le code 0 : beaucoup de serveurs finissent ainsi.
- **Ce que la commande laisse derrière elle** (`&`) s'arrête avec son shell, sous Linux et macOS. `Ctrl+Z` n'y met rien en pause : personne ne pourrait la reprendre.
- **Le journal de travail** garde le départ, puis la fin (`ended`), liés par un `TaskId`. Sans ligne de fin, il dit « En cours ou interrompue » : il ne sait pas lequel. Un VYRON plus ancien ignore cette ligne.

## Ce qui n'y est pas encore
- Une tâche n'est pas dans la liste de ce qui tourne : un serveur y ferait attendre l'agent sans fin.
- Un terminal, un agent externe et une autre fenêtre de VYRON ne sont pas dans la liste.
- La liste ne range pas les travaux par importance, et n'est pas un bac à sable : un programme peut lire vos fichiers, comme vous. Ranger viendra avec P3-02 ; [un mur](../security/sandboxing.md) entoure déjà les commandes de l'agent dans une copie, sous Linux et macOS.
