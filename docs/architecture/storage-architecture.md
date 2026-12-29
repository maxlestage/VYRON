# VYRON : ce qui est gardé, et où

*Où VYRON range ce qu'il garde, dans quel format, et comment le journal de l'IA montre qu'on y a touché (P1-08), et les enchaînements reprennent après une coupure (P3-03, 28/12/2026). Les formats, un par un, sont dans [les contrats](api-contracts.md).*

## Deux façons de garder

| Quoi | Où | Pourquoi |
|---|---|---|
| Vos réglages, un thème, les tâches et la mémoire d'un projet | des fichiers de texte | vous les lisez, les changez et les partagez vous-même |
| Ce que VYRON retient pour lui : session, conversations, copies, historique | des fichiers, un par sujet, dans son dossier de données | petits, lus en entier, réparables à la main |
| Les enchaînements lancés | un fichier par exécution, dans `workflows/`, une ligne par événement | on y ajoute seulement, et les cinquante derniers suffisent |
| Les fichiers gardés | une fiche par version, et un fichier par contenu, dans `artifacts/` | un contenu peut peser des centaines de mégaoctets, et sert à plusieurs versions |
| Ce que gardent vos extensions | un dossier par extension, dans `extensions-kept/`, à vos seuls droits | effacé d'un geste, ou avec l'extension |
| Ce que vos extensions ont fait de leurs droits | un fichier par extension, dans `extensions-used/` : un nombre, une date et le dernier fichier ou la dernière adresse, jamais un contenu | effacé avec l'extension ; perdu, seul le compte repart de zéro |
| Le journal de l'IA | une base SQLite, `ai-journal/journal.sqlite` | il grandit sans fin : on y ajoute, on y cherche, on n'en lit qu'un morceau |

Une base ne sert que là où un fichier ne va plus. Vos réglages restent des fichiers lisibles, et une base abîmée n'y change rien : elle est dans un autre dossier.

## Le journal de l'IA

La crate `vyron-journal` le tient. Rien n'est créé avant la première ligne, et rien ne quitte l'ordinateur.

**Ce qui y est** : la demande et le modèle, les fichiers envoyés (leur nom et le nombre de lignes), chaque action de l'agent et ce qui en est sorti, chaque question et votre réponse, ce que vous avez accepté, refusé ou annulé, et la fin de la tâche. Cela vaut pour l'agent de VYRON, un agent externe, les questions à l'assistant et une modification demandée dans l'éditeur. Toutes les lignes d'une tâche ont le même numéro (`TaskId`) et portent leur projet.

**Ce qui n'y est pas** : le contenu des fichiers, les réponses de l'IA, la complétion pendant la frappe, et les petits outils d'IA qui ne font que proposer un texte (message de commit, traduction, relecture). Un agent externe agit lui-même : le journal garde ce qu'il a dit faire et ce que vous avez répondu, pas ce qu'il aurait fait sans le dire. De ses questions, il garde d'abord la commande, l'adresse et les fichiers, là où un lien mène compris, puis le titre que l'agent leur donne : un titre qui ment ne cache rien.

**Les secrets** : chaque texte passe par le masque de `vyron-security` avant d'être écrit, et il est coupé à 4 000 caractères. Un secret que rien ne fait reconnaître n'est pas masqué.

### Une modification se voit

Chaque ligne porte un sceau : une empreinte SHA-256 de tout ce qu'elle dit et du sceau de la ligne d'avant. À côté, `journal.end` garde le numéro et le sceau de la dernière ligne.

| Ce qu'on fait au fichier | Ce que la fenêtre en dit |
|---|---|
| changer une ligne | son numéro : elle n'est plus celle qui a été écrite |
| retirer des lignes au milieu, ou à la fin | les numéros qui manquent |
| remettre une copie plus ancienne | les numéros qui manquent ; la ligne suivante le note aussi, pour toujours |
| retirer `journal.end` | on ne sait plus si la fin a été coupée |

Le contrôle relit toutes les lignes à chaque ouverture de la fenêtre. **Sa limite** : un programme qui a les mêmes droits que vous peut refaire tout le journal, sceaux et repère compris. Sur votre propre ordinateur, on peut garantir qu'une modification faite au passage se voit, pas qu'elle soit impossible.

### Il est gardé sans limite, et vous seul l'effacez

C'est votre décision du 27 décembre 2026. *Tout effacer* vide la base, récupère la place et retire les fichiers abîmés mis de côté. La première ligne du nouveau journal dit qu'il a été effacé et combien de lignes il avait ; les numéros continuent. Ni l'agent ni une extension n'ont de quoi l'effacer.

### Quand quelque chose ne va pas

- **Le fichier est abîmé** : il est mis de côté sous un autre nom, un nouveau commence par une ligne qui le dit, et un message vous donne sa place.
- **Une version plus récente de VYRON l'a écrit** : celle-ci n'y touche pas, et le dit une fois.
- **Il ne peut pas être écrit** (disque plein, autre fenêtre) : l'agent n'est pas arrêté. Jusqu'à 10 000 lignes attendent, et un message le dit.
- **VYRON se ferme** : il attend jusqu'à dix secondes que les dernières lignes soient sur le disque. Tué d'un coup, il peut perdre celles de la dernière seconde.

Deux fenêtres écrivent dans le même journal, chacune à son tour. Le travail se fait dans un fil à part : l'agent et la fenêtre n'attendent jamais le disque.

## Les enchaînements lancés

Chaque exécution a son fichier, `workflows/<projet>/<heure>-<hasard>.jsonl`. Une ligne dit un fait : l'exécution commence (et ses étapes, telles qu'elles étaient), une étape part, une étape finit, l'exécution reprend, elle est finie.

**Chaque fait est sur le disque avant que la suite ne parte.** VYRON tué, le fichier s'arrête au dernier fait écrit : une étape partie et jamais finie est celle qui a été coupée. Une dernière ligne coupée en deux est laissée de côté. *Reprendre*, c'est relire ces faits dans l'ordre et repartir de là : le rejeu ne lance rien, il ne fait que retrouver l'état.

**Pourquoi des fichiers et pas la base** : une exécution s'écrit au fil de l'eau, se lit en entier et s'oublie en entier. Un fichier fait les trois, et un fichier abîmé ne perd que lui.

**Ce qui y est** : les étapes et leurs commandes, comment chacune a fini, en combien de temps, et ses 200 dernières lignes de sortie, de 1 000 caractères au plus, passées par le masque des secrets. Vos seuls droits. Les cinquante dernières exécutions de chaque projet sont gardées ; *Effacer l'historique* les retire toutes.

**Ce qui n'y est jamais** : la valeur d'une clé donnée à une étape. Le fichier garde son nom ; la clé, et les commandes auxquelles vous l'avez donnée, sont dans le trousseau du système, sous `workflow:<projet>:<nom>`.

**Ce qui n'a pas changé** : la fin d'une étape qui nomme ses fichiers garde aussi l'empreinte de ce qu'elle a lu et de ce qu'elle a fait, un nombre calculé sur leur contenu, pas ce contenu. C'est là que VYRON regarde pour [ne pas la refaire](../platform/workflow-engine.md#ne-pas-refaire-ce-qui-na-pas-changé) : sans historique, tout est refait.

**Ce que vous laissez démarrer tout seul** est à côté, dans `workflows/<projet>/alone.json` : chaque enchaînement accepté, mot pour mot, pour voir le moindre changement. Un fichier abîmé, ou d'un VYRON plus récent, n'accorde rien. *Effacer l'historique* n'y touche pas : la case se décoche dans la fenêtre.

**Les déploiements** sont à côté aussi, dans `workflows/<projet>/deliveries.json` : la cible, le commit et son titre, l'étiquette, le nombre de fichiers modifiés, l'heure, la durée et la fin ; aucune commande, aucune clé. Chacun est noté **avant** sa première étape : s'il ne peut pas l'être, rien ne part. Les cinq cents derniers sont gardés, et *Déploiements › Effacer l'historique* les retire tous. Un verrou par cible empêche deux fenêtres d'y déployer en même temps ; un déploiement dont le verrou est libre et la fin absente est dit coupé.

**Deux fenêtres** : celle qui exécute tient un verrou que le système relâche si elle meurt. L'autre voit que l'exécution avance ailleurs, et ne peut ni la reprendre ni l'effacer.

## Les fichiers gardés

Ce qu'une étape fabrique et [demande de garder](../platform/artifacts.md) est dans `artifacts/<projet>/`. Un contenu y est une fois, dans `files/`, sous un nom qui est son empreinte SHA-256. Une version est une fiche `<empreinte>.json` : ses fichiers, leur taille, quand et par quelle étape elle a été faite, [d'où elle vient](../platform/artifacts.md#doù-vient-une-version), et si vous la gardez.

**Un contenu est complet ou absent** : il est copié à côté, relu, puis renommé. VYRON tué au milieu, la copie inachevée est balayée au ménage suivant.

**Le ménage efface un contenu quand plus aucune fiche ne le nomme.** Si une fiche ne peut pas être lue, il n'en efface aucun : elle pourrait le nommer. Deux fenêtres ne rangent pas en même temps, un verrou les met l'une derrière l'autre.

**`aside/`** ne sert que pendant que vous refaites une version : une copie du projet, effacée à la fin. VYRON tué au milieu, elle l'est à la fois suivante.

**Ce qui n'y change rien** : *Effacer l'historique* laisse les fichiers gardés. Ils peuvent contenir ce que la commande y a mis, et VYRON ne les lit pas pour y masquer un secret : ils ne quittent pas l'ordinateur, avec vos seuls droits.

## Ajouter quelque chose à garder

1. Un fichier d'abord ; une base seulement s'il grandit sans fin ou s'il faut y chercher.
2. Un numéro de version, et [un contrat](api-contracts.md).
3. Rien de secret, ou masqué avant d'écrire ; droits réservés à vous seul.
4. Un fichier abîmé est mis de côté, jamais effacé, et cela se dit.
5. Pour le journal : une ligne dit un fait. Elle ne donne aucun droit, et rien dans VYRON ne la relit pour décider.
