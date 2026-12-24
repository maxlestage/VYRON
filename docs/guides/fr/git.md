# Travailler avec Git

[English](../en/git.md) · **Français** · [Español](../es/git.md) · [Tous les guides](../../../README.fr.md#guides)

VYRON utilise le `git` de votre ordinateur, avec vos identifiants. Un dossier sans dépôt se voit proposer d'en créer un.

## Voir les modifications

- Dans la marge, du vert pour les lignes ajoutées, du bleu pour les lignes modifiées, une marque rouge pour les lignes retirées. Un clic montre les anciennes lignes, les remet, ou **indexe cette modification seule**.
- Au bout de la ligne du curseur : qui l'a modifiée en dernier, quand, et pourquoi.
- Dans l'explorateur, une lettre pour chaque fichier modifié (M, A, U, D).

## Valider

`Ctrl+Maj+G` ouvre la vue Git : `+` indexe, `−` retire de l'index. Écrivez le message, `Ctrl+Entrée` valide. Le bouton ✦ à côté de *Valider* écrit le message avec l'IA, dans le style de vos derniers commits.

## Comprendre un changement

En haut des modifications, dépliez *Comprendre ce changement* (ou *Comprendre › Git : comprendre ce changement*). Avant de valider, VYRON y dit :

- ce que deviendrait la note de *Santé du projet*, et ce qui la fait bouger ;
- les secrets que vous alliez valider, avec leur ligne ;
- les fichiers à regarder de près : ceux qui changent souvent, ceux que plus personne de présent ne connaît, ceux qu'une autre personne connaît surtout, et à qui demander une relecture ;
- les tests trouvés pour chaque fichier de code.

Si vous avez indexé des modifications, elles seules sont lues. *Depuis main* dit la même chose de tous les commits de votre branche.

Les tests sont trouvés en lisant le code : ceux qui importent le fichier ou portent son nom. VYRON ne mesure pas quelles lignes ils exécutent. La première lecture parcourt tout l'historique et prend quelques secondes dans un grand dépôt ; rien n'est envoyé.

## Branches et synchronisation

Un clic sur la branche dans la barre d'état liste les branches ; tapez un nouveau nom pour en créer une. Récupérer, tirer et pousser sont en tête de la vue Git.

## Un projet en ligne, sans le cloner

*Fichier › Ouvrir un projet en ligne…* ouvre un projet de deux façons :

- **Dans la liste des vôtres** : *Choisir dans mes projets…*, sur GitHub, GitLab, Gitea, Forgejo, Bitbucket ou Azure DevOps, serveurs d'entreprise compris. Vous connectez votre compte une fois : VYRON ouvre la page du site où créer un jeton, dit quels droits choisir, et vous collez le jeton. Vos projets s'affichent ; tapez pour chercher, `↑` `↓` et `Entrée` pour choisir.
- **Par son adresse**, sur n'importe quel serveur Git.

Choisissez une branche : le projet s'ouvre comme un dossier.

- **Ce qui est sur votre ordinateur** : une copie légère, sans l'historique, que VYRON range pour vous. Vous n'avez rien à cloner. Elle ne se met pas à jour toute seule : vous le demandez quand vous voulez. Votre code s'exécute ici, pas sur le serveur.
- **Ce qui n'est pas publié n'existe qu'ici.** Enregistrer écrit sur cet ordinateur. Le titre de la fenêtre dit combien de fichiers ne sont pas publiés.
- **Publier** : *Fichier › Publier…*. Cochez les fichiers, lisez les différences, dites ce que vous avez changé, choisissez une nouvelle branche ou celle du projet. VYRON montre ce qui va partir, et signale les mots de passe et les fichiers privés. Il ouvre ensuite dans votre navigateur la page où proposer la branche.
- **Rien n'est écrasé** : si quelqu'un a changé la branche entre-temps, VYRON s'arrête et vous laisse choisir : reprendre ces changements, ou publier sur une nouvelle branche.
- **Reprendre ce qui a changé en ligne** : le bouton est dans la vue Git (ou *Git : tirer (pull)*). Votre travail est d'abord copié à part, puis réuni avec celui des autres. Si les deux ne vont pas ensemble, VYRON montre les fichiers à régler : vous gardez votre version, celle en ligne, ou vous ouvrez le fichier. *Remettre mon travail comme avant* annule tout, jusqu'à la prochaine publication. Si la branche a été réécrite en ligne, VYRON vous le demande avant de changer quoi que ce soit.
- **Mode restreint** : tant que vous n'approuvez pas le projet, rien de ce qu'il contient ne s'exécute.
- **Ranger vos projets** : *Fichier › Mes projets en ligne…* montre ceux qui sont sur cet ordinateur, la place qu'ils prennent, et lesquels contiennent du travail non publié. Vous les ouvrez, les mettez à jour ou les retirez d'ici.
  - *Mettre à jour* apporte la dernière version. Si VYRON a besoin de votre avis, il ne change rien et propose *Ouvrir et mettre à jour*.
  - *Retirer…* ne change rien en ligne. VYRON refuse si le projet contient du travail non publié, un document pas encore enregistré compris. Il ne voit pas le texte non enregistré dans d'autres programmes : fermez-les d'abord. S'il contient des fichiers que Git ignore, ou des tags et des notes créés ici, VYRON vous en montre la liste, puis met le projet dans la Corbeille : la place est libérée quand vous la videz. Pour le retrouver, remettez-le à sa place, puis relancez VYRON.
- **Avoir l'historique** : dans la même fenêtre, *Récupérer l'historique complet* télécharge tous les anciens commits de la branche. Hotspots, Knowledge Map, Secret History, l'historique du dépôt et l'auteur de chaque ligne marchent ensuite dans ce projet, une fois approuvé. Pour un vieux projet, cela peut être long ; vous pouvez l'arrêter.

Pour ouvrir un projet par son adresse, VYRON utilise ce que Git utilise déjà, ou un jeton d'accès ; pour la liste de vos projets, il faut un jeton. C'est le même pour tout un site (sur Azure DevOps, pour une organisation) : il sert à lister, à ouvrir et à publier. Un jeton va dans le trousseau de votre ordinateur, ou n'est gardé que jusqu'à la fermeture ; jamais dans un fichier. Donnez-lui ces droits, et pas plus :

| Serveur | Droits du jeton |
| --- | --- |
| GitHub | *Fine-grained token*, les projets que VYRON peut voir, *Contents* en lecture et écriture ; *Metadata* en lecture vient avec (*Workflows* aussi pour changer les fichiers de GitHub Actions) |
| GitLab | `read_api` et `write_repository` (`read_api` et `read_repository` pour lire seulement) ; `write_repository` seul ouvre un projet par son adresse, mais ne permet pas de voir la liste |
| Gitea, Forgejo | `read:user` et `write:repository` (`read:user` et `read:repository` pour lire seulement) |
| Bitbucket (bitbucket.org) | un jeton d'API *with scopes*, pour l'application Bitbucket : `read:user:bitbucket`, `read:workspace:bitbucket`, `read:repository:bitbucket` et `write:repository:bitbucket` (sans le dernier pour lire seulement). Un mot de passe d'application ne convient pas |
| Bitbucket Data Center | *HTTP access token* de votre compte : *Project read* et *Repository write* (*Project read* et *Repository read* pour lire seulement) |
| Azure DevOps | *Personal access token*, pour une seule organisation : *Code: Read & write* (*Code: Read* pour lire seulement) |
| Azure DevOps Server | le même droit, avec un jeton créé sur ce serveur |

- **Bitbucket** : sur bitbucket.org, la liste n'a que les projets de vos espaces de travail. Si l'on vous a invité à un projet d'un autre espace, ouvrez-le par son adresse.
- **Azure DevOps** : un jeton ne sert que pour une organisation. Donnez l'adresse avec son nom, par exemple `https://dev.azure.com/mon-organisation` ; pour une autre organisation, il faut un autre jeton. Sur le serveur d'une entreprise, donnez l'adresse de la collection, par exemple `https://serveur.exemple.fr/tfs/DefaultCollection`. Si votre organisation interdit les jetons, ouvrez le projet par son adresse, avec *Ma connexion Git habituelle*.

**Ce qui n'est pas encore essayé** : de vrais projets publics de GitHub, GitLab et Gitea se sont ouverts. Le reste n'a été essayé que sur des serveurs d'imitation : connecter un compte, publier, reprendre ce que d'autres ont changé et récupérer l'historique complet, sur tous ces sites ; et même ouvrir un projet, sur Forgejo, Bitbucket, Azure DevOps et les serveurs d'entreprise.

*Comptes…*, dans la fenêtre *Ouvrir un projet en ligne*, montre les sites connectés et les oublie : VYRON efface alors le jeton de cet ordinateur. Il existe toujours sur le site ; un lien mène à la page où le supprimer. Dans le trousseau du système, un jeton est au nom de `VYRON`, avec `git:` suivi de l'adresse du site, par exemple `git:https://git.exemple.fr` (sur Azure DevOps, avec l'organisation : `git:https://dev.azure.com/mon-organisation`).

Ce que VYRON ne fait pas encore : récupérer les versions (tags), dont Changelog Writer a besoin, et télécharger les gros fichiers de Git LFS et les sous-modules. Il faut Git 2.31 ou plus récent.

Les dix dernières copies de votre travail mises à part restent dans le projet, sous les noms `refs/vyron/aside/` de Git.

## Mettre de côté, regarder en arrière

- La case en tête des modifications les met de côté (`git stash`) ; *Mis de côté* les réapplique.
- *Git : historique du dépôt* dessine les commits en graphe. Depuis un commit : créer une branche, l'annuler, l'appliquer ici (cherry-pick), ou *Rebase depuis ici…*.
- `Ctrl+Alt+T` montre l'histoire d'un fichier, commits Git et enregistrements locaux, pour comparer ou remettre une ancienne version.
- *Git : copier le lien des lignes* donne un lien GitHub (GitLab, Bitbucket, Azure DevOps…) vers les lignes sélectionnées.

## Les conflits

Après une fusion ou un rebase, chaque conflit est coloré, et une barre garde un côté, l'autre, les deux, ou demande à l'IA. Un bandeau dit ce que git est en train de faire : *Continuer*, *Passer ce commit* ou *Abandonner*.

## Plusieurs branches à la fois

`Ctrl+Alt+W` (*Parallel Workspaces*) garde plusieurs branches ouvertes côte à côte, chacune dans son dossier avec ses onglets.
