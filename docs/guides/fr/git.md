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
- les tests trouvés pour chaque fichier de code ;
- les fichiers qui changent presque toujours avec ceux-là, et qui manquent ici : c'est une habitude lue dans vos 100 derniers commits, à vous de juger.

Si vous avez indexé des modifications, elles seules sont lues. *Depuis main* dit la même chose de tous les commits de votre branche.

Les tests sont trouvés en lisant le code : ceux qui importent le fichier ou portent son nom. Une fois les lignes mesurées dans Test Radar, celles que vous ajoutez sans test sont signalées. La première lecture parcourt tout l'historique et prend quelques secondes dans un grand dépôt ; rien n'est envoyé.

## Branches et synchronisation

Un clic sur la branche dans la barre d'état liste les branches ; tapez un nouveau nom pour en créer une. Récupérer, tirer et pousser sont en tête de la vue Git.

- **Fusionner** : *Git : fusionner une branche ici…*, puis choisissez-la : ses commits arrivent dans la branche où vous êtes. Enregistrez vos fichiers avant. Si les deux ont changé les mêmes lignes, la vue Git montre les fichiers à régler, ou abandonne la fusion. Pour en parler d'abord à plusieurs : [les demandes de fusion](merge-requests.md).
- **Supprimer** : *Git : supprimer une branche…*. VYRON dit d'abord si des commits ne sont nulle part ailleurs, et lesquels. Seule la branche de cet ordinateur est supprimée ; celle du site reste. Le message donne son dernier commit : `git branch nom commit` la remet.
- **Cloner** : *Fichier › Cloner un projet Git…*, son adresse ou votre liste, une branche, puis le dossier où le mettre. Vous avez tout l'historique et toutes les branches, dans un dossier à vous. Un jeton donné à VYRON n'y est pas écrit : pour tirer et pousser, Git se connecte à sa façon.

## Préparer une version

*Outils › Changelog Writer* (`Ctrl+Alt+Y`) range les commits depuis la dernière étiquette et propose le numéro suivant. *Préparer la version…* fait le reste, dans un projet entier de cet ordinateur :

- **Les fichiers** : VYRON montre ceux qui disent la version (`Cargo.toml`, `package.json`, `pyproject.toml`…) et ceux qui changent avec eux, comme `Cargo.lock`. Cochez ceux qui prennent le nouveau numéro ; un fichier d'un autre numéro reste comme il est.
- **Enregistrer et étiqueter** : le numéro, le journal dans `CHANGELOG.md`, un commit de ces seuls fichiers, puis l'étiquette. Vos autres changements restent à part. *Changer seulement les fichiers* s'arrête avant Git.
- **Envoyer** : rien ne part sans votre oui. VYRON dit la branche, l'étiquette et où elles vont ; les deux partent ensemble, ou aucune.
- **La page de la version** : une fois l'étiquette envoyée, *Page de la version sur…* regarde ce qu'il y a sur GitHub, GitLab, Gitea ou Forgejo. S'il n'y a pas encore de page, VYRON montre le titre, les notes lues dans `CHANGELOG.md`, le projet et votre compte, puis la crée après votre oui. *Publier v1.2.0…*, à côté de l'étiquette choisie, y mène aussi pour une version déjà faite. Si l'étiquette n'est pas sur le serveur, VYRON propose de l'envoyer d'abord : sans elle, le site en poserait une autre, au mauvais endroit.
- **Les fichiers de la version** : *Joindre un fichier…*, au même endroit, ajoute ce que les gens téléchargent (un paquet, un programme). Un fichier de clés ou de mots de passe est refusé. Les fichiers partent avant la page : elle est montrée avec tous, ou pas du tout. Sur GitLab, ils sont rangés parmi les paquets du projet et la page y mène. Un espace ou un accent dans un nom devient un point, comme sur GitHub.
- **D'où viennent ces fichiers** : pour ceux qu'une étape d'enchaînement a [faits et gardés](../../platform/artifacts.md), VYRON écrit dessous l'étape et le commit, et avertit si ce n'est pas celui de l'étiquette. Une case ajoute `provenance.jsonl`, qui le dit à ceux qui téléchargent, avec les commandes et les outils. [Ce qu'il contient](../../platform/provenance.md).
- **Vérifier un téléchargement** : avec les fichiers part `SHA256SUMS`, la liste de leurs empreintes, sauf si vous décochez la case. Si Git signe déjà vos commits (`user.signingkey`), une autre case signe cette liste avec la même clé, SSH ou OpenPGP ; VYRON ne voit ni la clé ni son mot de passe. Une fois tout téléchargé dans un même dossier : `sha256sum -c SHA256SUMS`, puis `gpg --verify SHA256SUMS.asc SHA256SUMS`, ou pour SSH `ssh-keygen -Y verify -f signataires -I nora@example.com -n file -s SHA256SUMS.sig < SHA256SUMS`, où `signataires` contient l'adresse et la clé publique.
- **Publier les paquets** : *Paquets*, à côté de la page de la version, montre ceux du projet pour crates.io, npm et PyPI. *Voir ce qui partirait* les prépare sans rien envoyer, et montre chaque fichier ; un fichier de clés arrête tout. Après votre oui, l'envoi se fait dans le terminal, avec votre compte : VYRON ne voit ni jeton ni mot de passe. Il faut être sur l'étiquette, sans changement en attente. [Ce qui est vérifié](../../platform/packages.md).

VYRON s'arrête si l'étiquette existe déjà, ou si un de ces fichiers a des changements que vous n'avez pas encore enregistrés.

## Un projet en ligne, sans le cloner

*Fichier › Ouvrir un projet en ligne…* ouvre un projet de deux façons :

- **Dans la liste des vôtres** : *Choisir dans mes projets…*, sur GitHub, GitLab, Gitea, Forgejo, Bitbucket ou Azure DevOps, serveurs d'entreprise compris. Vous connectez votre compte une fois : VYRON ouvre la page du site où créer un jeton, dit quels droits choisir, et vous collez le jeton. Vos projets s'affichent ; tapez pour chercher, `↑` `↓` et `Entrée` pour choisir.
- **Par son adresse**, sur n'importe quel serveur Git.

Choisissez une branche : le projet s'ouvre comme un dossier. S'il est très gros, vous pouvez [ne télécharger que certains dossiers](#ne-télécharger-que-certains-dossiers).

- **Ce qui est sur votre ordinateur** : une copie légère, sans l'historique, que VYRON range pour vous. Vous n'avez rien à cloner. Elle ne se met pas à jour toute seule : vous le demandez quand vous voulez. Votre code s'exécute ici, pas sur le serveur.
- **Ce qui n'est pas publié n'existe qu'ici.** Enregistrer écrit sur cet ordinateur. Le titre de la fenêtre dit combien de fichiers ne sont pas publiés.
- **Publier** : *Fichier › Publier…*. Cochez les fichiers, lisez les différences, dites ce que vous avez changé, choisissez une nouvelle branche ou celle du projet. VYRON montre ce qui va partir, et signale les mots de passe et les fichiers privés. Il ouvre ensuite dans votre navigateur la page où proposer la branche.
- **Rien n'est écrasé** : si quelqu'un a changé la branche entre-temps, VYRON s'arrête et vous laisse choisir : reprendre ces changements, ou publier sur une nouvelle branche.
- **Reprendre ce qui a changé en ligne** : le bouton est dans la vue Git (ou *Git : tirer (pull)*). Votre travail est d'abord copié à part, puis réuni avec celui des autres. Si les deux ne vont pas ensemble, VYRON montre les fichiers à régler : vous gardez votre version, celle en ligne, ou vous ouvrez le fichier. *Remettre mon travail comme avant* annule tout, tant que vous n'avez ni publié, ni téléchargé d'autres fichiers du projet depuis. Si la branche a été réécrite en ligne, VYRON vous le demande avant de changer quoi que ce soit.
- **Mode restreint** : tant que vous n'approuvez pas le projet, rien de ce qu'il contient ne s'exécute.
- **Ranger vos projets** : *Fichier › Mes projets en ligne…* montre ceux qui sont sur cet ordinateur, la place qu'ils prennent, et lesquels contiennent du travail non publié. Vous les ouvrez, les mettez à jour ou les retirez d'ici.
  - *Mettre à jour* apporte la dernière version. Si VYRON a besoin de votre avis, il ne change rien et propose *Ouvrir et mettre à jour*.
  - *Retirer…* ne change rien en ligne. VYRON refuse si le projet contient du travail non publié, un document pas encore enregistré compris. Il ne voit pas le texte non enregistré dans d'autres programmes : fermez-les d'abord. S'il contient des fichiers que Git ignore, ou des tags et des notes créés ici, VYRON vous en montre la liste, puis met le projet dans la Corbeille : la place est libérée quand vous la videz. Pour le retrouver, remettez-le à sa place, puis relancez VYRON.
- **Avoir l'historique** : dans la même fenêtre, *Récupérer l'historique complet* télécharge tous les anciens commits de la branche. Hotspots, Knowledge Map, Secret History, l'historique du dépôt et l'auteur de chaque ligne marchent ensuite dans ce projet, une fois approuvé ; certains demandent aussi [tous ses fichiers](#ne-télécharger-que-certains-dossiers). Pour un vieux projet, cela peut être long ; vous pouvez l'arrêter.

Pour ouvrir un projet par son adresse, VYRON utilise ce que Git utilise déjà, ou un jeton d'accès ; pour la liste de vos projets, il faut un jeton. C'est le même pour tout un site (sur Azure DevOps, pour une organisation) : il sert à lister, à ouvrir et à publier. Un jeton va dans le trousseau de votre ordinateur, ou n'est gardé que jusqu'à la fermeture ; jamais dans un fichier. Donnez-lui ces droits, et pas plus :

| Serveur | Droits du jeton |
| --- | --- |
| GitHub | *Fine-grained token*, les projets que VYRON peut voir, *Contents* en lecture et écriture ; *Metadata* en lecture vient avec (*Workflows* aussi pour changer les fichiers de GitHub Actions ; *Actions* en lecture pour suivre la CI d'un projet privé, en écriture pour la relancer) |
| GitLab | `read_api` et `write_repository` (`read_api` et `read_repository` pour lire seulement) ; `write_repository` seul ouvre un projet par son adresse, mais ne permet pas de voir la liste ; `api` pour relancer la CI ou créer la page d'une version |
| Gitea, Forgejo | `read:user` et `write:repository` (`read:user` et `read:repository` pour lire seulement) |
| Bitbucket (bitbucket.org) | un jeton d'API *with scopes*, pour l'application Bitbucket : `read:user:bitbucket`, `read:workspace:bitbucket`, `read:repository:bitbucket` et `write:repository:bitbucket` (sans le dernier pour lire seulement). Un mot de passe d'application ne convient pas |
| Bitbucket Data Center | *HTTP access token* de votre compte : *Project read* et *Repository write* (*Project read* et *Repository read* pour lire seulement) |
| Azure DevOps | *Personal access token*, pour une seule organisation : *Code: Read & write* (*Code: Read* pour lire seulement) |
| Azure DevOps Server | le même droit, avec un jeton créé sur ce serveur |

- **Bitbucket** : sur bitbucket.org, la liste n'a que les projets de vos espaces de travail. Si l'on vous a invité à un projet d'un autre espace, ouvrez-le par son adresse.
- **Azure DevOps** : un jeton ne sert que pour une organisation. Donnez l'adresse avec son nom, par exemple `https://dev.azure.com/mon-organisation` ; pour une autre organisation, il faut un autre jeton. Sur le serveur d'une entreprise, donnez l'adresse de la collection, par exemple `https://serveur.exemple.fr/tfs/DefaultCollection`. Si votre organisation interdit les jetons, ouvrez le projet par son adresse, avec *Ma connexion Git habituelle*.

**Ce qui n'est pas encore essayé** : de vrais projets publics de GitHub, GitLab et Gitea se sont ouverts. Le reste n'a été essayé que sur des serveurs d'imitation : connecter un compte, ne télécharger que certains dossiers, publier, reprendre ce que d'autres ont changé, récupérer l'historique complet et télécharger un gros fichier de Git LFS, sur tous ces sites ; et même ouvrir un projet, sur Forgejo, Bitbucket, Azure DevOps et les serveurs d'entreprise.

*Comptes…*, dans la fenêtre *Ouvrir un projet en ligne*, montre les sites connectés et les oublie : VYRON efface alors le jeton de cet ordinateur. Il existe toujours sur le site ; un lien mène à la page où le supprimer. Dans le trousseau du système, un jeton est au nom de `VYRON`, avec `git:` suivi de l'adresse du site, par exemple `git:https://git.exemple.fr` (sur Azure DevOps, avec l'organisation : `git:https://dev.azure.com/mon-organisation`).

**Les gros fichiers de Git LFS** ne viennent pas avec le projet : à leur place, ouvrir un de ces fichiers montre une page avec sa taille et *Télécharger*. Vous voyez où en est le téléchargement, et *Arrêter* l'arrête aussitôt. Une fois arrivé, le fichier s'ouvre comme les autres. Quand d'autres changent un gros fichier que vous avez, VYRON vous dit après la mise à jour qu'une nouvelle version est à télécharger.

- Un gros fichier que vous avez changé ne peut pas encore être publié : VYRON le montre dans la fenêtre de publication et ne l'envoie pas.
- VYRON ne télécharge pas un gros fichier qu'un programme doit transformer, ni ceux qu'un projet garde sur un autre serveur que le sien.

Ce que VYRON ne fait pas encore : récupérer les versions (tags), dont Changelog Writer a besoin, publier un gros fichier de Git LFS changé, et télécharger les sous-modules. Il faut Git 2.31 ou plus récent.

Les dix dernières copies de votre travail mises à part restent dans le projet, sous les noms `refs/vyron/aside/` de Git.

### Ne télécharger que certains dossiers

Pour un très gros projet : vous voyez tout, et vous ne téléchargez que ce qu'il vous faut. S'il n'est pas si gros, ouvrez-le en entier : rien n'y manquera.

- **Choisir** : une fois la branche choisie, cliquez sur *Choisir les dossiers…*. Le projet s'ouvre avec les seuls fichiers de sa racine. Cochez les dossiers voulus, puis *Télécharger*. VYRON dit combien de fichiers ils ont ; leur taille n'est pas connue d'avance.
- **En choisir d'autres plus tard** : *Fichier › Dossiers du projet en ligne…*, ou *Choisir les dossiers…* dans la vue Git. *Tout télécharger* apporte le reste.
- **Les noms gris avec un nuage** sont en ligne seulement. Ouvrez un de ces fichiers : une page propose *Télécharger* ou *Télécharger son dossier*. VYRON ne le montre jamais vide, et refuse de créer un fichier à sa place.
- **La recherche et les outils** ne lisent que ce qui est sur votre ordinateur, et disent combien de fichiers leur manquent. Les agents sont prévenus aussi : ils ne doivent pas recréer ces fichiers.
- **Ce qui demande tous les fichiers** : Knowledge Map, Code Timeline, Repo Weight, Secret History, l'auteur de chaque ligne et les différences d'un ancien commit. Utilisez d'abord *Tout télécharger*. Knowledge Map, Secret History et l'auteur de chaque ligne demandent en plus *Récupérer l'historique complet* ; Hotspots n'a besoin que de l'historique.
- **Publier** : rien ne se perd, ce que vous n'avez pas téléchargé reste en ligne tel quel. Si un programme a écrit à la place d'un fichier que vous n'avez jamais vu, VYRON ne le publie pas sans vous : *Télécharger la version en ligne et comparer* montre les différences et garde votre version.
- **Si le serveur ne sait pas envoyer un projet par morceaux**, VYRON le dit : ouvrez alors le projet en entier, avec le bouton à côté.
- **Si une ouverture en entier est longue**, VYRON propose *Arrêter et choisir les dossiers* quand le serveur le permet. Ce qui était déjà reçu est perdu.
- **Les limites** : ce qui est en ligne seulement ne peut être ni renommé, ni déplacé, ni supprimé avant d'être téléchargé. Un programme lancé ici ne voit pas ces fichiers : une compilation peut échouer. VYRON ne sait pas retirer un seul dossier déjà téléchargé : pour libérer la place, publiez votre travail, retirez le projet (*Fichier › Mes projets en ligne…*), puis rouvrez-le avec *Choisir les dossiers…*. Les gros fichiers de Git LFS ne viennent pas avec *Tout télécharger* : ouvrez celui qu'il vous faut, puis *Télécharger*.

## Mettre de côté, regarder en arrière

- La case en tête des modifications les met de côté (`git stash`) ; *Mis de côté* les réapplique.
- *Git : historique du dépôt* dessine les commits en graphe. Depuis un commit : créer une branche, l'annuler, l'appliquer ici (cherry-pick), ou *Rebase depuis ici…*.
- `Ctrl+Alt+T` montre l'histoire d'un fichier, commits Git et enregistrements locaux, pour comparer ou remettre une ancienne version.
- *Git : copier le lien des lignes* donne un lien GitHub (GitLab, Bitbucket, Azure DevOps…) vers les lignes sélectionnées.

## Les conflits

Après une fusion ou un rebase, chaque conflit est coloré, et une barre garde un côté, l'autre, les deux, ou demande à l'IA. Un bandeau dit ce que git est en train de faire : *Continuer*, *Passer ce commit* ou *Abandonner*.

## Plusieurs branches à la fois

`Ctrl+Alt+W` (*Parallel Workspaces*) garde plusieurs branches ouvertes côte à côte, chacune dans son dossier avec ses onglets.
