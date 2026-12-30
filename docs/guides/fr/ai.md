# Travailler avec l'IA

[English](../en/ai.md) · **Français** · [Español](../es/ai.md) · [Tous les guides](../../../README.fr.md#guides)

Rien n'est envoyé tant que vous ne le demandez pas, et vous choisissez où.

## Choisir un modèle

L'élément IA de la barre d'état (ou l'écran d'accueil) choisit le fournisseur :

- **gratuit et sans clé** pour commencer (Pollinations) ;
- **sur votre ordinateur** : Ollama ou LM Studio, rien n'en sort ; les modèles Ollama se téléchargent depuis le même menu ;
- **une vingtaine de fournisseurs** (OpenRouter, Groq, Gemini, Mistral, Anthropic, OpenAI, DeepSeek…) ou tout serveur compatible OpenAI.

Une clé collée dans les réglages est gardée dans le trousseau du système, jamais dans le fichier de réglages. *Enregistrer et tester* la vérifie. Elle ne part jamais en clair (`http://`) vers un autre ordinateur : seulement en `https`, ou vers un modèle de votre machine.

## Vos secrets

Les mots de passe, clés et jetons que VYRON reconnaît sont masqués dans tout ce que VYRON envoie à un modèle, et remis à leur place dans une modification, une traduction ou une suggestion de code. Un secret que VYRON ne reconnaît pas partirait tel quel : relisez ce que vous envoyez. Un fichier privé (`.env`, clé) ne part chez un fournisseur en ligne qu'avec votre accord, et les suggestions n'y apparaissent pas.

## Demander

- `Ctrl+L` ouvre l'assistant. La sélection, ou le fichier et la ligne du curseur, accompagne la question. Les fonctions et les types que vos lignes utilisent ailleurs dans le projet l'accompagnent aussi. *Envoyé à l'IA avec votre question*, sous la réponse, dit tout ce qui est parti.
- `@` nomme un fichier, `@selection`, `@problems`, `@diff`, `@terminal`, ou ce que savent les outils du projet : `@hotspots`, `@experts`, `@tests`, `@historique`…
- Les règles du projet (`AGENTS.md`, `.vyron/rules.md`, `.cursorrules`…) accompagnent chaque question.
- Si une réponse cite un fichier qui n'est pas dans le projet, ou une ligne au-delà de la fin (`src/shop.py:90`), VYRON le dit sous la réponse. Une fonction ou un fait inventé, lui, ne se voit pas : vérifiez.

## Modifier le code

- `Ctrl+Maj+I` (*Modifier avec l'assistant*) : dites quoi changer ; la modification s'affiche ligne par ligne, `Ctrl+Entrée` l'accepte, `Échap` la refuse. L'IA reçoit aussi les fonctions et les types que vos lignes utilisent ailleurs dans le projet, les problèmes signalés dedans et les notes de l'équipe sur le fichier. *Extraits envoyés à l'IA* en donne la liste.
- Le ✦ devant un problème de *Problèmes* le corrige avec l'IA.
- Un clic droit : expliquer, documenter, écrire des tests, rendre plus rapide ou plus simple, traduire dans un autre langage.
- *AI Review* relit vos changements, et le ✦ du panneau Git écrit le message du commit. S'il y en a trop pour un seul envoi, les fichiers que vous écrivez passent avant ceux d'un outil (`Cargo.lock`). *Fichiers envoyés en entier à l'IA* dit, fichier par fichier, ce qui est parti et ce que l'IA n'a pas lu. D'un fichier privé, seul le nom part.
- Dans les outils (Decoder, Security Scanner, studios, terminal, traduction…), *Voir le texte envoyé à l'IA*, sous la réponse, montre ce qui est parti, les secrets reconnus remplacés par des points.
- *Activer ou couper les suggestions de l'IA* propose la suite, en gris ; `Tab` la prend. L'IA reçoit le texte autour du curseur, et les fonctions du projet que ces lignes utilisent. Survolez la marque *Tab* après la suggestion pour voir ce qui est parti.

## Laisser travailler l'agent

L'interrupteur *Agent* près de la question lui confie une tâche. Il lit, cherche et modifie le projet, ne lance une commande qu'avec votre accord, prouve une correction par les tests avant et après, et liste chaque fichier modifié : gardez-les ou annulez-les. Avec *Relire d'abord*, il n'écrit rien tant que vous n'avez pas accepté chaque morceau.

Avant de commencer, *Mission* sous la question dit jusqu'où il va : l'objectif, le niveau, les dossiers, ce qu'il peut utiliser et ses limites. Vous réglez ces limites sur place : étapes, temps, jetons, fichiers modifiés, commandes et tests. À l'une d'elles, il s'arrête et vous demande : *Continuer* lui en donne autant encore, *Terminer ici* garde ce qui est fait. Le temps que vous mettez à répondre ne compte pas.

Le niveau dit ce que l'agent peut faire, et VYRON l'arrête s'il essaie davantage. Au niveau 1, il conseille : il ne change aucun fichier et ne lance rien. Au niveau 2, il propose, et vous acceptez chaque changement. Au niveau 3, il agit, et demande encore votre accord pour une commande, un fichier privé ou un fichier qui exécute du code. Au niveau 4, sous Linux et macOS, il travaille seul dans une copie : ses commandes partent sans question, derrière [un mur](../../security/sandboxing.md) qui les y garde. Internet vous est encore demandé, et vous relisez tout à la fin.

À la fin, VYRON dit ce qui est prouvé, avec ses propres constats et non les mots de l'agent. *Terminé · prouvé par les tests* n'apparaît que si des tests ont réussi après le dernier changement. Sinon il est écrit *non prouvé*, et pourquoi : aucun test, des tests trop anciens, ou arrêtés avant la fin. La fiche dit aussi si un secret a été ajouté, quels fichiers relire en premier, ce que personne n'a vérifié, et les fichiers qui changent d'habitude avec ceux-là et sont restés tels quels.

Le rôle dit à qui vous confiez la mission. *Général* fait ce que vous demandez. *Relecture* lit ce que vous avez changé et dit ce qui peut casser, sans rien modifier ni lancer : VYRON vérifie qu'il a tout lu et que les endroits cités existent. *Sécurité* répond à chaque alerte de Security Scanner, sans rien modifier non plus ; VYRON nomme celles qui restent sans réponse. *Architecture* dit comment faire un changement, fichier par fichier.

*Développement* change le code et écrit les tests qui vont avec : sans un nouveau test réussi, le travail est montré comme *non prouvé*. *Débogage* cherche pourquoi quelque chose échoue et le corrige : VYRON retient les tests qu'il a vus échouer, puis réussir une fois le code changé. *Tests* écrit des tests et rien d'autre, dans une copie ; un autre fichier changé n'est pas repris, et VYRON compte les nouveaux tests qu'il voit réussir.

*Performance* rend quelque chose plus rapide : VYRON mesure la même commande cinq fois avant et cinq fois après, et n'écrit *plus rapide* que si l'écart est net. *Documentation* écrit des documents et rien d'autre ; VYRON vérifie que les fichiers cités et les liens existent. *Version* prépare la prochaine version, son numéro et ses nouveautés, et ne la publie jamais. Ces deux derniers ne lancent rien, et vous relisez avant que rien ne soit écrit.

Une mission peut passer d'un agent à l'autre. *→ +*, à côté du rôle, ajoute celui qui continue ; *Équipe conseillée* choisit d'après votre demande : *Débogage* et *Relecture* pour un bug, par exemple. Chacun part de ce que les précédents ont rendu et garde son métier. Celui qui relit peut renvoyer le travail une fois ; s'il demande encore une correction à la fin, VYRON le dit. Tout se passe dans une copie, avec un seul budget, et rien n'est écrit dans votre projet avant votre accord.

*Dans le projet* ou *Dans une copie*, au niveau 3 : dans une copie, l'agent modifie les fichiers et lance les tests à côté, et votre projet ne change qu'avec ce que vous acceptez à la fin. La copie n'a ni fichiers privés, ni ce que Git ignore : si les tests ont besoin de paquets, l'agent vous demande de les y installer. Ce qui n'est pas repris est nommé. VYRON garde ce choix.

*Confier à un autre agent, en même temps*, à côté du bouton d'arrêt, donne ce que vous venez d'écrire à un second agent. Le bouton « + » laisse aussi l'agent continuer à côté. Une liste en haut de l'assistant dit alors qui travaille, qui attend et ce qui est prêt à relire. Deux agents ne changent jamais le même fichier en même temps : le second attend que vous ayez accepté ou refusé les changements du premier, puis repart de là.

*Essayer une autre solution*, sous des changements proposés, redonne la même demande à l'agent ou au modèle choisi, sans lui montrer la première réponse. VYRON montre alors les deux côte à côte : fichiers, lignes, temps, coût. *Lancer les tests sur les deux* les essaie chacune dans sa copie du projet et nomme les tests que l'une casse. Vous en gardez une ; l'autre est refusée. Ce que Git ignore, comme des dépendances installées, manque dans ces copies. Le bouton n'apparaît pas quand l'agent de VYRON a déjà écrit dans le projet.

Sous Linux et macOS, un mur du système garde les commandes dans la copie : elles ne lisent ni vos autres fichiers, ni vos clés, et n'ont Internet que si la question le dit et que vous l'acceptez. Ailleurs, une commande que vous autorisez peut agir hors de la copie ; la fiche de la mission dit ce qu'il en est. Avec le [conteneur du projet](dev-container.md), les commandes se lancent dans un conteneur fait pour la copie.

*Où elle peut changer des fichiers* limite la mission à certains dossiers du projet : ailleurs, l'agent lit sans rien changer. VYRON garde ce choix pour chaque projet. Une commande que vous autorisez peut tout de même changer d'autres fichiers.

Le temps et les jetons sont vérifiés entre deux étapes : une longue commande peut donc dépasser un peu. Quand le fournisseur ne dit pas combien de jetons il a comptés, VYRON les estime. Un fichier changé par une commande n'entre pas dans le compte des fichiers. Arrêter la mission arrête aussi la commande en cours et ce qu'elle a lancé. Un agent externe a ses propres limites.

La conversation de chaque projet revient au lancement suivant. Si VYRON s'est fermé, même brusquement, pendant une mission, il vous la montre avec ce qui était fait : *Reprendre* repart de là, *Abandonner* la termine. L'agent relit alors les fichiers ; un changement seulement proposé, pas encore accepté, est perdu.

Une conversation reste sur votre ordinateur, 90 jours au plus sans être rouverte. VYRON y masque les secrets qu'il reconnaît, n'y met pas le texte des fichiers, ni une réponse qui suit la lecture d'un fichier privé. *Nouvelle conversation* efface la précédente du disque. Pour ne pas les garder : *Réglages › Garder les conversations*. Avec deux fenêtres sur le même projet, seule la première garde la sienne.

L'agent reçoit de même, avec sa tâche, ce que la sélection utilise, et la même liste est sous son travail. Pour un agent externe, elle dit ce que VYRON lui a donné ; ce qu'il lit ensuite dans la copie n'y est pas.

Il demande aussi avant de toucher à un fichier dont le contenu s'exécutera : un script, un fichier de build et ceux de l'intégration continue (GitHub Actions, GitLab CI, Forgejo, Gitea, Jenkins et les autres). Dans un dossier que vous n'avez pas approuvé, il lit et modifie les fichiers mais ne lance rien ; si vous ouvrez un autre dossier pendant qu'il travaille, il ne lance plus rien non plus.

Avant de changer ou d'effacer un fichier, VYRON en garde une copie sur votre ordinateur, 30 jours au plus et dans la limite de 1 Go. *Fichiers touchés par l'agent : les retrouver* (menu *Fichier* ou palette) les montre, même après avoir fermé VYRON : remettez un fichier, regardez-le ou enregistrez-le ailleurs, et effacez les copies quand vous voulez. Elles ne quittent pas votre ordinateur, mais elles ne sont pas chiffrées, celles des fichiers privés non plus.

*Journal de l'IA* (menu *Fichier*, *Comprendre* ou palette) garde ce que les agents ont fait, tâche par tâche : votre demande, les fichiers envoyés, chaque commande, chaque question avec votre réponse, et ce que vous avez accepté ou refusé. Il reste sur votre ordinateur, sans limite de durée, même si vous ne gardez pas les conversations, et vous seul pouvez l'effacer. Une ligne changée après coup se voit : la fenêtre donne son numéro. Le contenu des fichiers et les réponses de l'IA n'y sont pas ; les secrets reconnus sont masqués.

Avant une commande, VYRON copie de la même façon les fichiers du projet que Git ne pourrait pas rendre, et nomme ceux qu'il ne copie pas : dépendances, dossiers de compilation, fichiers trop gros. Quand il ne peut pas garder une copie, il vous demande avant de continuer. Ne sont pas couverts :

- une commande qui efface `.git`, réécrit des branches ou agit en dehors du projet ;
- un fichier créé pendant qu'une commande tourne ;
- ce qu'un agent externe écrit de lui-même dans le projet : il travaille dans une copie, mais il a les mêmes droits que vous.

Lisez donc chaque commande avant de l'autoriser.

Les commandes et les tests que l'agent lance ne reçoivent pas les mots de passe, clés et jetons que contiennent vos variables d'environnement (`PASSWORD`, `API_KEY`, `GITHUB_TOKEN`…), et leurs valeurs, à partir de 8 caractères, sont masquées dans ce que lit le modèle. Un test qui a besoin d'une clé échoue donc chez l'agent : lancez-le vous-même dans *Test Radar*.

Une commande de l'agent attend son tour, cinq minutes au plus : si *Test Radar*, *Performance Observatory* ou *Build Flow* travaille déjà dans le projet, le panneau dit ce qu'elle attend, puis elle part. Ce que vous lancez vous-même part toujours tout de suite. VYRON ne voit pas ce qui tourne dans un terminal, dans un agent externe ou dans une autre fenêtre de VYRON.

VYRON reconnaît ces variables à leur nom : un mot de passe rangé sous un autre nom, ou dans une adresse comme `DATABASE_URL`, est transmis à la commande. Cela évite une fuite par accident, pas un programme malveillant : ce qui s'exécute a les mêmes droits que vous.

## Donner des outils à l'agent (MCP)

Un serveur d'outils est un programme installé sur votre ordinateur qui donne à l'agent ce que VYRON n'a pas : vos tickets, votre base, votre navigateur… Il parle le protocole MCP, et sa notice dit comment le lancer.

1. Dans *Préférences*, *Assistant*, *Serveurs d'outils (MCP)*, choisissez *Ajouter un serveur…* : un nom, son programme, ses arguments, un par ligne. Si sa notice donne un bloc JSON, collez-le à la place du programme : il remplit le reste.
2. S'il lui faut une clé, mettez-la dans une variable de votre ordinateur et écrivez le nom de cette variable dans *Avancé*, jamais sa valeur.
3. *Vérifier* le lance un moment dans un dossier vide et montre ses outils, sans s'en servir.

**Un service en ligne** donne parfois une adresse au lieu d'un programme : collez-la à la même place (`https://…`), avec le nom de la variable qui contient sa clé. VYRON n'envoie cette clé qu'à cette adresse. Ce que l'agent donne à ses outils part vers ce service, après votre accord. Un service où il faut se connecter dans le navigateur n'est pas encore pris en charge.

Le serveur démarre avec une mission qui peut agir, dans un dossier approuvé, et s'arrête avec elle. Avant chaque outil, l'agent demande votre accord et montre ce qu'il lui donne ; *Toujours* vaut pour cet outil, le temps de la mission. VYRON ne sait pas ce que fait un outil : il a vos droits, peut agir hors du projet, et rien ne permet alors de revenir en arrière. Un projet ne peut pas ajouter de serveur. Les agents externes ne reçoivent que ceux que vous cochez pour eux.

## Travailler avec un agent externe

Un agent externe est un programme de votre ordinateur, qui sait travailler avec un éditeur (protocole ACP). VYRON n'en choisit aucun pour vous. *Voir la liste publique…*, au même endroit, en [installe un après votre accord](../../ai/external-agents.md#la-liste-publique).

1. Dans *Préférences*, *Assistant*, *Agents externes*, choisissez *Ajouter un agent…*. Donnez-lui un nom, puis écrivez le nom de son programme : VYRON le cherche et montre où il l'a trouvé. S'il trouve OpenCode ou Gemini CLI, [essayés tous les deux](../../ai/external-agents.md), il propose de remplir le formulaire. Sa notice dit quels arguments il faut pour le protocole ACP ; écrivez-en un par ligne. Un projet ne peut ni en ajouter, ni en changer un.
2. Cliquez sur *Vérifier*. VYRON lance l'agent un moment dans un dossier vide, sans votre projet, et dit ce qui ne va pas : programme introuvable, argument oublié, connexion à faire. Si l'agent demande que vous vous connectiez, choisissez comment.
3. Choisissez le mode où il demande avant d'agir, d'après ses propres descriptions, puis *Enregistrer*.
4. Dans l'assistant, allumez *Agent*, puis choisissez-le au-dessus de votre question.
5. Au premier lancement, lisez ce que VYRON vous dit avant d'accepter.

Une vérification réussie ne dit pas que votre compte ou votre clé sont bons : vous le verrez à votre première demande. VYRON ne garde aucune clé d'agent. Si le vôtre lit une clé dans une variable, ajoutez le nom de cette variable dans *Avancé*. Si l'agent refuse votre compte plus tard, *Vérifier* propose aussi de vous connecter de nouveau. Si VYRON, ouvert depuis le Dock ou le menu, ne voit pas la variable, ouvrez-le depuis votre terminal.

Il travaille dans une copie du projet. La copie protège votre projet, où VYRON n'écrit que ce que vous acceptez, mais pas le reste de votre ordinateur, où l'agent peut lire, modifier ou effacer des fichiers et utiliser Internet, comme tout programme que vous lancez.

L'agent vous demande votre accord selon ses propres réglages : si VYRON ne sait pas dans quel mode il demande, il vous propose ceux de l'agent. Pour modifier un fichier de la copie, il n'a pas à vous demander : à la fin, vous relisez chaque changement et choisissez ce que VYRON écrit. Si l'agent s'arrête au milieu, ce qu'il avait fait vous est quand même proposé.

VYRON lui prête aussi ce qu'il comprend du projet : sa santé, ses derniers tests, les notes de l'équipe, l'historique, qui connaît quel fichier, ce qui utilise une fonction. L'agent le demande quand il en a besoin ; il ne peut que lire, et les secrets sont masqués. Comme vos fichiers, ce qu'il demande part au service qu'il utilise, et la liste de ce qui lui est donné ne le montre pas. Pour ne rien prêter, décochez *Lui prêter ce que VYRON comprend du projet* dans ses réglages.

Si l'agent écrit malgré tout dans le dossier d'origine, VYRON ne l'en empêche pas, mais vous signale à la fin les fichiers changés sans relecture. Il ne signale pas ceux que Git ignore ou que vos réglages excluent.

Ce que vous acceptez est écrit ou supprimé dans votre projet une fois gardée une copie de ce que cela remplace, et vous pouvez l'annuler. Plus tard, même après avoir fermé VYRON, *Fichiers touchés par l'agent : les retrouver* vous le rend. Si aucune copie ne peut être gardée, rien n'est écrit sans votre accord. Un fichier que vous avez mis en lecture seule reste tel quel : ni l'agent, ni ce que vous acceptez de lui ne le remplace.

## Comparer

*IA : comparer des modèles* envoie une même demande à quatre modèles au plus et montre côte à côte leurs réponses, leur vitesse et leur coût.
