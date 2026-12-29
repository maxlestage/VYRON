# Déployer, et revenir en arrière

[English](../en/deploy.md) · **Français** · [Español](../es/deploy.md) · [Tous les guides](../../../README.fr.md#guides)

Un enchaînement peut mettre votre projet en ligne, ou le copier là où il sert. VYRON vous montre ce qui va partir, attend votre accord, et retient quelle version est en place. Aucun service n'est imposé : ce sont vos propres commandes.

## Dire où il va

Dans `vyron.workflow.toml`, à la racine du projet :

```toml
format = 1

[[workflow]]
id = "online"
name = "Mettre en ligne"
target = "production"
address = "https://boutique.example.com"
back = "undo"

[[workflow.step]]
id = "tests"
run = "npm test"

[[workflow.step]]
id = "send"
run = "sh scripts/deploy.sh"

[[workflow]]
id = "undo"
name = "Revenir en arrière"

[[workflow.step]]
id = "put-back"
run = "sh scripts/put-back.sh"
```

- `target` nomme la cible. Vous pouvez en avoir plusieurs, « essai » et « production » par exemple, chacune avec son enchaînement.
- `address` est la page à ouvrir pour voir le résultat. Elle est facultative.
- `back` nomme l'enchaînement qui remet une version d'avant. Il est facultatif aussi : certaines cibles ne le permettent pas.

Vos commandes reçoivent trois variables : `VYRON_TARGET`, `VYRON_COMMIT` et `VYRON_VERSION`, l'étiquette de ce commit. Une valeur inconnue est vide. Pour revenir en arrière, ce sont celles de la version choisie : à votre commande d'aller la reprendre.

### Partir d'un modèle

*Outils › Enchaînements › Ajouter un déploiement…* propose les commandes de plusieurs services : Cloudflare Workers, Docker Compose, Firebase, Fly.io, HOSTRIX, Kubernetes, Netlify, Vercel, ou la copie d'un dossier par SSH. Celui dont le fichier est dans votre projet, `fly.toml` par exemple, vient en premier.

- VYRON vous montre les lignes, puis les ajoute au fichier. Rien n'est lancé, et *Annuler la modification* les retire.
- Relisez-les : le nom de l'application, le dossier ou l'adresse du serveur sont à adapter.
- Le service lui-même n'est pas dans VYRON : installez son programme et connectez-vous comme il le demande. Sinon, retirez le `#` devant `keys` : VYRON demandera la clé et la gardera dans le trousseau.
- Seul le modèle de HOSTRIX sait remettre une version d'avant. Pour les autres, écrivez l'enchaînement et nommez-le dans `back`.

## Déployer

1. Ouvrez *Outils › Enchaînements* et choisissez-le. Sous son nom : la cible, ce qui y est en place et depuis quand.
2. *Déployer…* montre ce qui partirait : la version, les commits de plus, ceux qui disparaîtraient, et les fichiers modifiés qui ne sont dans aucun commit.
3. *Déployer maintenant* lance toutes les étapes. Si le projet a changé depuis la question, rien ne part et VYRON la pose de nouveau.

Un déploiement ne démarre jamais tout seul, et ne reprend pas au milieu. S'il échoue ou s'arrête en route, VYRON dit que ce qui est en place n'est pas certain.

## Revenir à une version d'avant

*Déploiements* montre ceux du projet, du dernier au premier. *Y revenir…*, à côté d'une version qui avait réussi, pose la même question, puis lance l'enchaînement nommé par `back`.

## Ce qu'il faut savoir

- VYRON ne connaît que ce qui est parti de cet ordinateur, les cinq cents derniers déploiements. Il ne regarde pas la cible : si quelqu'un d'autre y déploie, il ne le sait pas.
- « Réussi » veut dire que vos commandes ont fini sans erreur. Ajoutez une étape qui vérifie la page, si vous pouvez.
- Une clé de serveur se donne avec `keys`, jamais dans le fichier : voir [Lancer et déboguer](run-and-debug.md).
- Ce qui part est ce qui est dans le dossier. Un fichier que vous changez pendant l'envoi peut partir aussi.
