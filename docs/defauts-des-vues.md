# Les défauts trouvés par les tests des vues

Relevés le 22/12/2026 en écrivant un test par outil, par panneau et par écran de studio (B-11 de [la feuille de route 3.0](feuille-de-route-3.0.md)), puis vérifiés un par un dans le code. Aucun n'a été corrigé pendant B-11, qui n'ajoutait que des tests.

**Tous sont corrigés depuis le 23/12/2026** (B-13), chacun avec un test, ainsi que quatre autres trouvés en relisant les corrections (54 à 57), puis ce qu'elles avaient laissé de côté (59 à 67). Le 24/12/2026 (P1-03 de [la feuille de route 4.0](feuille-de-route-4.0.md)), le changement de projet a été repris partout : 68 à 84. Le 26/12/2026 (P1-04, première séance), ce qui suit un fichier écrit : 85 à 96.

*Essayé* : reproduit par un essai. *Lu* : vu dans le code, puis reproduit avant d'être corrigé.

## Ce qui trompe ou fait perdre quelque chose

| N° | Où | Défaut | Vérifié |
| --- | --- | --- | --- |
| 1 | Database Studio | `ALTER TABLE … DROP COLUMN` part sans la confirmation que `DROP TABLE` demande | essayé |
| 2 | Database Studio | la pastille de risque d'un script ne regarde que sa première instruction | lu |
| 3 | Database Studio | Échap dans une cellule en cours d'écriture ferme tout le studio | lu |
| 4 | Database Studio | l'erreur d'un script disparaît aussitôt, effacée par la relecture des tables | lu |
| 5 | Dependency Guardian | une vérification arrêtée remplace la précédente et se présente comme complète | lu |
| 6 | Dependency Guardian | l'export SBOM annonce « 0 vulnérabilité connue » quand aucun serveur n'a répondu | essayé |
| 7 | Security Scanner | après une relecture du projet, la réponse du modèle peut s'afficher sous un autre problème | lu |
| 8 | Test Radar | un essai en cours quand on change de projet est noté dans l'historique du nouveau | lu |
| 9 | Security Toolkit | le mot de passe généré reste après la fermeture ; mots de passe et clés restent après certaines actions | lu |
| 10 | Security Toolkit | des hachages salés (`$1$`, `$apr1$`, phpass, `{SSHA}`) sont dits « sans sel » | essayé |
| 11 | Security Toolkit | de 5 à 9 échecs, une adresse est à bloquer mais le journal est dit sans trace d'attaque | essayé |
| 12 | Decoder | au-delà de 64 Kio, les empreintes sont celles du début du texte, sans le dire | essayé |
| 13 | Model Studio | un modèle `.h5` ou `.keras` est mal reconnu | essayé |
| 14 | Agent | les fichiers refusés ou annulés comptent parmi les « fichiers modifiés » | lu |
| 15 | Assistant | le coût d'une réponse arrêtée ou en échec n'est pas montré | lu |

## Ce qui montre un résultat faux

| N° | Où | Défaut | Vérifié |
| --- | --- | --- | --- |
| 16 | Log Lens | la dernière ligne d'un journal sans fin de ligne n'est jamais montrée | lu |
| 17 | Log Lens | au-delà de 16 Mo, « Ouvrir à la ligne » mène à la mauvaise ligne | lu |
| 18 | Log Lens | une entrée à la limite d'une barre est comptée dans une et montrée pour deux | lu |
| 19 | Decoder | « Encodé en … » garde l'encodage du texte précédent | essayé |
| 20 | Changelog Writer | la version proposée ne suit pas les commits décochés | essayé |
| 21 | Observatory | le graphe d'un essai très court dit encore « Mesure… » une fois fini | lu |
| 22 | Regex Lab | l'extrait JavaScript garde `(?P<nom>…)`, que JavaScript refuse, et perd l'option `x` | lu |
| 23 | Web Security Check | une configuration nginx utile de deux lignes est cachée ; des configurations vides sont montrées | lu |
| 24 | Web Security Check | les lignes qui cachent la version du serveur sont proposées sans raison | lu |
| 25 | Database Studio | « lignes modifiées » après `CREATE TABLE` reprend le nombre d'avant | essayé |
| 26 | Database Studio | une clé étrangère sans colonne nommée est lue vers `rowid` | essayé |
| 27 | Database Studio | sous un filtre, le total est celui de toute la table | lu |
| 28 | Database Studio | le plan de la requête précédente reste sous une erreur | lu |
| 29 | Database Studio | filtre, ordre et page perdus après tout script | lu |
| 30 | Database Studio | « Lancer quand même » ne fait rien, sans le dire, si le SQL a changé | lu |
| 31 | Database Studio | « Lecture seule » coché après l'ouverture ne vaut que pour la vue | lu |
| 32 | Database Studio | les vues sont comptées parmi les tables | lu |
| 33 | Model Studio | deux tableaux JSON sans exemple commun ont des « doublons » : les crochets | essayé |
| 34 | Model Studio | tableaux JSON et CSV : le lien donne le rang de l'exemple, pas sa ligne | essayé |
| 35 | Model Studio | un journal JSONL en CRLF ou d'une seule ligne est refusé | essayé |
| 36 | Model Studio | une perte infinie est dite NaN | lu |
| 37 | Model Studio | les liens des lignes fautives suivent le champ, pas le fichier vérifié | lu |
| 38 | Model Studio | l'estimation LoRA compte 0,5 % des poids, sa note dit 1 % | lu |
| 39 | Game Studio | une mécanique copiée sous un nom numéroté quitte son dossier | lu |
| 40 | Game Studio | sans nom, le dossier annoncé n'est pas celui qui est créé | lu |
| 41 | Security Toolkit | l'heure de « Vu pour la dernière fois » est coupée | essayé |

## Ce qui gêne ou se lit mal

| N° | Où | Défaut | Vérifié |
| --- | --- | --- | --- |
| 42 | Build Flow, Guardian, Observatory | fermer ne rend pas le clavier à l'éditeur | lu |
| 43 | Security Lab | les liens d'un problème ouvert ne répondent pas au clic | essayé |
| 44 | Security Lab | l'onglet des jetons ne défile pas | lu |
| 45 | Ollama | Entrée pendant un téléchargement ferme la fenêtre sans rien télécharger | lu |
| 46 | Security Toolkit | DNS et sous-domaines : le bouton est actif pour une adresse IP et ne fait rien | lu |
| 47 | Security Toolkit | TLS, DNS, sous-domaines, mots de passe : erreurs techniques en anglais dans toutes les langues | lu |
| 48 | Security Toolkit | le rapport d'un journal collé a un titre sans nom | lu |
| 49 | Security Toolkit, Security Lab, Web Security Check | « Configuration copiée » pour toute copie | lu |
| 50 | Quinze vues | sans projet ouvert, ils parlent tous des dépendances ; l'actualisation, des manifestes | lu |
| 51 | Port Monitor | aucun port libre trouvé : « Aucun port ne correspond » | lu |
| 52 | Code Playground | un programme qui ne démarre pas n'est pas nommé dans les derniers essais | essayé |
| 53 | Project Graph | le dossier de la racine a un nom vide | lu |

## Trouvés pendant les corrections

| N° | Où | Défaut | Vérifié |
| --- | --- | --- | --- |
| 54 | Santé du projet, assistant | « aucune vulnérabilité connue » quand aucun serveur n'a répondu (même cause que le n° 6) | essayé |
| 55 | Database Studio | `EXPLAIN ANALYZE DELETE …`, qui efface vraiment, part sans confirmation ; « Plan d'exécution » d'une telle requête aussi | essayé |
| 56 | Database Studio | un filtre qui contient `;` peut lancer une seconde requête | essayé |
| 57 | Terminal, sous Linux | une commande très courte paraît parfois n'avoir rien affiché : sa sortie est perdue si la fenêtre lit l'écran quand elle se termine | essayé |
| 59 | Observatory | les tuiles d'un essai trop court affichent 0 comme une mesure | essayé |
| 60 | Decoder | la réponse du modèle reste quand le texte change | essayé |
| 61 | Database Studio | un filtre qui finit par un commentaire cache la limite de la page | essayé |
| 62 | Database Studio | lancer un script abandonne les cellules modifiées non envoyées | essayé |
| 63 | Database Studio | « 1 tables » | essayé |
| 64 | Log Lens | le comptage des lignes d'un journal de plusieurs gigaoctets ne s'interrompt pas | essayé |
| 65 | Fil d'Ariane, plan du fichier | si le serveur de langage refuse ou ne sait pas encore répondre pendant qu'il prépare le projet, le symbole courant manque jusqu'à la modification suivante | essayé |
| 66 | Model Studio | rouvert sur un autre fichier, il montre encore le rapport du précédent | essayé |
| 67 | Model Studio | quand un autre fichier est saisi, rien ne dit que le rapport affiché est celui du précédent | essayé |

## Un projet quitté qui restait dans le suivant

Trouvés en écrivant P1-03 et corrigés avec lui. Le n° 58 (Build Flow, Observatory : une tâche en cours rangée dans le nouveau projet) est retiré de la liste : sa première correction n'agissait qu'en rouvrant la fenêtre de l'outil ; le n° 68 le remplace. Chaque test de l'interface est dans `crates/vyron-ui/src/heard/tests.rs`, ceux des outils et des studios dans leur propre fichier.

| N° | Où | Défaut | Vérifié |
| --- | --- | --- | --- |
| 68 | Tous les outils liés au projet, dont Build Flow, Observatory, Guardian, Test Radar | fenêtre fermée, la tâche en cours continue et garde le projet quitté ; fenêtre ouverte, l'outil montre encore l'ancien projet | essayé |
| 69 | Threat Model, assistant (`@hotspots`…) | une question préparée dans un projet part après l'ouverture d'un autre | essayé |
| 70 | Work Journal | une note en cours d'écriture passe dans le projet suivant | essayé |
| 71 | Fichiers touchés par l'agent | la question « remettre comme avant ? » d'un projet est posée dans un autre | essayé |
| 72 | Repo Weight | un dépôt compacté après qu'on l'a quitté est annoncé sans dire lequel | essayé |
| 73 | Espaces de travail | l'espace créé dans un projet **non approuvé** devient approuvé si le projet ouvert entre-temps l'est ; et la personne y est emmenée | essayé |
| 74 | Vue Git | le message du prochain commit, « Modifier la dernière validation » et les questions posées passent au projet suivant ; un envoi en cours empêche de lire le suivant | essayé |
| 75 | Historique Git | les commits du projet quitté restent, avec leurs actions | essayé |
| 76 | Message de commit et relecture par l'IA | écrits pour un projet, donnés au suivant | essayé |
| 77 | Tâches | « Relancer » lance dans un projet la commande d'un autre ; deux tâches du même nom se partagent un terminal | essayé |
| 78 | Client HTTP | la permission d'envoyer une variable du système, donnée dans un projet, vaut dans le suivant | essayé |
| 79 | Visites guidées, mentions `@fichier` | ceux du projet quitté restent proposés | essayé |
| 80 | Pipeline et autres outils qui lisent Git | ouverts pendant l'approbation du dossier, ils continuent de dire qu'il n'y a pas de Git | essayé |
| 81 | Les trois studios | la mécanique écrite pour un jeu s'enregistre dans un autre ; les fichiers et les bases du projet quitté restent proposés | essayé |
| 82 | Santé du projet | sa fenêtre ouverte garde la note du projet après la fermeture du dossier | essayé |
| 83 | Mémoire du projet, Test Radar | l'entrée ou la commande en cours d'écriture est perdue quand on regarde un autre projet | essayé |
| 84 | Log Lens, Data Viewer, Model Studio | relus dans le projet suivant, ils reprennent le fichier d'un onglet de l'ancien | essayé |
| 85 | Agent, Code Timeline | un fichier récrit ou supprimé par l'agent n'y laisse ni le texte d'avant, ni le sien | essayé |
| 86 | Changements proposés, Code Timeline | un changement accepté ne garde que le texte d'avant, dit « Enregistré » alors qu'il ne l'a pas été | essayé |
| 87 | Unicode Guard, Color Studio, Changelog Writer, Security Scanner | un fichier qu'ils corrigent n'est ni dans Code Timeline, ni aussitôt dans Git | essayé |
| 88 | Réglages du projet | changés par l'agent, un outil ou Git, ils restent sans effet jusqu'au prochain enregistrement | essayé |
| 89 | Security Scanner, Threat Model, Env Inspector, Guardian, studios, Git | le fichier créé, ou ramené par un pull, n'est pas dans l'explorateur | essayé |
| 90 | Agent | les fichiers que crée une commande qu'il lance ne sont pas dans l'explorateur | essayé |
| 91 | Code Timeline | ouverte pendant que le fichier est récrit, sa liste ne bouge pas | essayé |
| 92 | Changelog Writer, Env Inspector | **perte** : un fichier illisible, ou qui n'est pas en UTF-8, est pris pour vide et récrit ; Env Inspector ne regarde pas s'il est ouvert avec des changements | essayé |
| 93 | Security Scanner | corriger une ligne change toutes les fins de ligne d'un fichier Windows | essayé |
| 94 | Documents | **perte possible** : récrit pendant que VYRON l'ouvre ou le relit, ou juste après qu'il l'a enregistré, un fichier paraît à jour, et l'enregistrement suivant l'écrase sans rien demander | essayé |
| 95 | Image affichée | redessinée par un autre, l'ancienne reste montrée | essayé |
| 96 | Indentation d'un document | un `.editorconfig` écrit ne compte qu'à la réouverture du document | essayé |

## Ce qui reste

De P1-04, pour sa deuxième séance, **lus dans le code, pas encore corrigés** :

- « Remplacer dans le projet » sur des fichiers fermés ne garde aucune version et ne prévient pas Git ;
- renommer un symbole par un serveur de langage : un fichier fermé et illisible est passé en silence et compté comme changé ;
- la seconde image collée dans une note n'apparaît pas dans l'explorateur ;
- renommer un fichier Markdown récrit ses liens après que Git a été relu ;
- les serveurs de langage n'apprennent pas qu'un fichier non ouvert a changé ;
- Data Viewer et Hex View gardent ce qu'ils ont lu.

Le reste est corrigé, chacun avec un test. Deux choses voulues : les problèmes d'un fichier restent tant qu'il est ouvert, même quand son projet est quitté ; et Changelog Writer ne s'arrête pas au milieu d'une lecture de Git, mais ce qu'il a lu est jeté.

## À décider

- **Env Inspector** : dans un dépôt de plusieurs applications, le `.env` de l'une est comparé aux exemples de toutes les autres. C'est peut-être voulu.
