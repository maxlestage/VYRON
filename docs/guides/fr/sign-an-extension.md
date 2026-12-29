# Signer une extension

[English](../en/sign-an-extension.md) · **Français** · [Español](../es/sign-an-extension.md) · [Tous les guides](../../../README.fr.md#guides)

Pour commencer : [Écrire une extension](write-an-extension.md).

Signer une extension, c'est permettre à VYRON de reconnaître la suite. Quand quelqu'un a installé une version signée avec votre clé, seule votre clé peut la mettre à jour : une autre personne ne peut pas donner la sienne sous le même nom.

## Votre clé, une seule fois

```sh
vyron --new-extension-key ~/nora.key
```

VYRON écrit la clé dans ce fichier, que vous seul pouvez lire sous Linux et macOS, et affiche cinq groupes de quatre signes, comme `7C1E 09AB 52F0 D3E8 4B66`. Publiez ces signes à côté de votre extension : c'est ce que les autres compareront.

- **Ne donnez jamais le fichier**, et ne le mettez pas dans un dépôt. Qui l'a peut signer à votre place. VYRON refuse de l'écrire dans le dossier d'une extension, ou sur un fichier qui existe.
- **Gardez-en une copie.** VYRON ne peut pas la refaire. Sans elle, vous repartez avec une autre clé, et chaque personne doit désinstaller l'extension avant de prendre la suite.

## Signer

```sh
vyron --sign-extension mon-extension ~/nora.key
```

VYRON lit l'extension comme s'il l'installait, et écrit `extension.sig` à côté d'`extension.toml`. Donnez ce fichier avec les autres. Faites-le en dernier : un signe changé ensuite, et l'extension est refusée.

## La mettre dans un catalogue

```sh
vyron --publish-extension mon-extension mon-catalogue
```

Le dossier `mon-catalogue` se met tel quel sur un site : il s'ajoute dans VYRON [par son adresse](extensions.md#le-catalogue-de-quelquun-dautre). Une version publiée ne change plus, et la suivante demande la même clé. Du dossier vide au catalogue : [Votre première extension](first-extension.md).

Vous y avez trouvé un défaut, et la suite n'est pas prête ? Retirez-la, avec la raison :

```sh
vyron --withdraw-extension nora.liste mon-catalogue "Elle oublie la dernière ligne."
```

Qui a cette version, ou une d'avant, le lit dans VYRON ; une version suivante se publie comme d'habitude.

## Ce que voit la personne qui l'installe

- **La première fois**, la fenêtre dit *Signée avec la clé…*, avec les signes à comparer. VYRON ne sait pas qui vous êtes : le nom d'auteur est celui que l'extension se donne, seule la clé est sûre.
- **Sans signature**, elle dit *Sans signature*, et que rien ne dit qui l'a faite. Elle peut quand même être installée.
- **Une mise à jour signée par la même clé** s'installe sans autre question, sauf si elle demande un droit de plus.
- **Une mise à jour signée par une autre clé, ou qui ne l'est plus, est refusée**, et rien ne change. Pour la prendre quand même, il faut d'abord désinstaller celle qui est là, avec ce qu'elle garde.
- **Un fichier changé depuis la signature** la fait refuser aussi, même pour une première installation.

Ce qui vient avec VYRON, ou de son catalogue en ligne, est signé par VYRON : sa carte dit *Fournie par VYRON*, et rien d'autre ne peut en prendre la place.

## Ce que cela ne dit pas

- Une signature dit de qui vient une extension, pas qu'elle est bonne : ses permissions et le bac à sable la limitent de la même façon.
- Une ancienne version signée par la même clé peut remplacer une plus récente, depuis un dossier.
- Une extension installée sans signature peut être remplacée par n'importe quelle autre du même nom ; si celle-ci est signée, sa clé est montrée d'abord.

## Le fichier

`extension.sig` est un texte TOML, avec `format = 1`, la clé publique `key` et la signature `signature` (Ed25519, en base64). Ce qui est signé est la ligne `VYRON extension`, puis une ligne pour chaque fichier, son SHA-256 en hexadécimal, une espace et son nom : `extension.toml`, le code (`extension.wasm` ou `main.ry`) et `README.md` s'il y en a un. Un autre outil peut donc la faire ou la vérifier.
