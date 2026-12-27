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
Ce que mesurent Performance Observatory et Build Flow continue quand vous ouvrez un autre projet, et reste au leur. La fenêtre en décide (`Host::goes_on`) : **non** si vous fermez le dossier, s'il n'est plus approuvé, ou si le projet est en ligne, car sa copie peut être retirée.

- La barre du bas le dit au départ, puis à la fin, avec le nom du projet. Dans l'autre projet, la fenêtre de l'outil garde une ligne et un bouton *Arrêter* : un programme qui tourne n'est jamais hors de vue.
- Au retour, vous le retrouvez en cours, ou avec son résultat.
- **Trente minutes au plus** loin de son projet (`measured::AWAY`) : un serveur observé tournerait sinon pour toujours. L'arrêt est dit, et redit au retour.
- Test Radar s'arrête toujours avec son projet, et garde les tests arrêtés.

## Une seule fin
Quand un outil finit, il le dit par `Host::run_over` : tout le dossier est annoncé comme changé ([les événements](event-system.md)), et la barre du bas dit la fin, avec le nom du projet si un autre est affiché. Un arrêt demandé ne dit rien : vous le savez.

## Ce qui empêche un retour en arrière
- `one_way_to_run.rs` lit le code et refuse une commande lancée autrement. Il nomme les programmes avec lesquels on dialogue : débogueurs, serveurs de langage.
- `asks_before_running.rs` vérifie que chaque départ passe par la question de confiance.
- La règle, en relisant : `Ended` se lit sans cas « autre ». Une fin nouvelle demande alors sa réponse partout où on en lit une.

## Ce qui n'y est pas encore
- **Les tâches** ont leur terminal, où vous tapez : VYRON sait qu'elles sont parties, pas comment elles ont fini. C'est la séance 6 de P1-06.
- Un terminal, un agent externe et une autre fenêtre de VYRON ne sont pas dans la liste.
- La liste ne range pas les travaux par importance, et n'est pas un bac à sable : un programme peut lire vos fichiers, comme vous. Ranger viendra avec P3-02 ; [un mur](../security/sandboxing.md) entoure déjà les commandes de l'agent dans une copie, sous Linux et macOS.
