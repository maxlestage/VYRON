# Les extensions

[English](../en/extensions.md) · **Français** · [Español](../es/extensions.md) · [Tous les guides](../../../README.fr.md#guides)

## Installer

La pièce de puzzle (ou *Outils › Extensions*) liste les extensions installées, avec leurs permissions, un interrupteur et un bouton pour les retirer, puis le catalogue livré avec VYRON, installé en un clic. *Installer depuis un dossier…* prend un `extension.toml` et son `.wasm`, ou son `main.ry`.

Sous *En ligne*, *Chercher en ligne* lit le catalogue publié avec le site de VYRON : rien n'est envoyé que les demandes de ses fichiers. Il propose ce qui n'est pas encore là ; le catalogue est signé par VYRON, et chaque fichier est comparé au SHA-256 qu'il donne avant toute installation, et une extension faite pour une autre API dit de mettre à jour VYRON ou l'extension.

Leurs commandes sont dans la palette ; elles agissent sur la sélection ou le mot du curseur.

## Le catalogue de quelqu'un d'autre

Au bas de *En ligne*, collez l'adresse d'un catalogue et cliquez *Ajouter ce catalogue*. Celle du dossier suffit, en `https://`. Il se lit à côté de celui de VYRON, avec les mêmes demandes et rien d'autre.

- VYRON vérifie que chaque fichier est celui que le catalogue annonce, pas ce qu'il vaut. N'ajoutez que ceux de personnes à qui vous faites confiance.
- La question d'installation et la carte disent de quel catalogue vient l'extension.
- Ses mises à jour viennent du même catalogue. Un autre n'en propose que si le même auteur les a signées.
- Il ne peut ni prendre le nom d'une extension de VYRON, ni retirer ce qui vient d'ailleurs.
- *Retirer* l'enlève de la liste ; ce qui en vient reste installé, sans mise à jour.

Au-delà de huit extensions, un champ les cherche par leurs mots. Un projet n'ajoute jamais de catalogue : l'adresse est dans vos réglages, `extensions.catalogs`. Pour lire un autre catalogue à la place de celui de VYRON, dans une entreprise par exemple : `VYRON_CATALOG=https://…/index.json` (sa signature est vérifiée s'il en a une).

## Les tenir à jour

Si vous avez des extensions, VYRON lit ce catalogue au démarrage, puis une fois par jour, en même temps qu'il cherche sa propre mise à jour (Préférences › Mises à jour arrête les deux). Quand l'une a une nouvelle version, un message le dit une fois, un point marque la pièce de puzzle, et sa carte la propose. Rien n'est installé sans votre clic.

Si la nouvelle version demande plus, une fenêtre montre à part ce qui est nouveau et ce que vous aviez déjà permis. Une mise à jour qui échoue, ou que l'arrêt de l'ordinateur coupe au milieu, laisse l'ancienne version en place, avec ce qu'elle garde.

Quand une extension est retirée du catalogue, parce qu'elle a un défaut par exemple, VYRON le dit au démarrage à ceux qui l'ont, avec la raison ; sa carte la garde, en tête de liste. Il n'éteint rien à votre place, et ne propose plus cette version.

## Sûres par construction

Chaque extension tourne en WebAssembly dans un bac à sable Wasmtime : ni fichiers, ni réseau, ni horloge, ni processus, seulement ce que ses permissions accordent, demandées avant l'installation. Elle est arrêtée si elle dure trop ou prend trop de mémoire. Une empreinte est gardée à l'installation : une extension modifiée ensuite sur le disque est désactivée.

Celle qui a besoin d'un service sur Internet parle à une seule adresse, écrite en entier dans la fenêtre qui l'installe. VYRON fait les demandes, refuse tout autre endroit, et garde sa clé dans le trousseau : l'extension ne la voit jamais. Les fichiers qui gardent des secrets ne lui sont pas donnés, et chaque demande est dans le journal de sa carte ([les détails](extension-services.md)).

La fenêtre qui installe une extension dit aussi de qui elle vient : *Sans signature*, ou *Signée avec la clé…*, avec des signes à comparer à ceux que publie son auteur. Ensuite, une mise à jour qui n'est pas signée par la même clé est refusée ([les détails](sign-an-extension.md)).

## Ce qu'elle a fait de ses droits

Sa carte le dit, droit par droit : jamais, ou combien de fois, quand et sur quoi la dernière. Une commande lancée par vous, seule ou par un enchaînement compte pareil. Si elle demande ce qu'elle n'a pas le droit d'avoir, c'est refusé, et la carte le montre sans que vous l'ouvriez. C'est VYRON qui compte, pas l'extension ; il ne garde ni ce qu'elle a lu, ni ce qu'elle a écrit ou envoyé, et la retirer efface le compte.

## Celles qui se lancent toutes seules

Une extension peut demander à se lancer quand vous ouvrez un fichier, ou quand vous l'enregistrez, pour ranger un texte par exemple. C'est une permission à part, demandée avant l'installation ; une mise à jour qui l'ajoute repose la question. Ce qu'elle change à l'enregistrement est enregistré aussitôt, et *Annuler* le reprend. Votre frappe et vos enregistrements ne l'attendent jamais : si vous écrivez pendant qu'elle travaille, votre texte reste tel quel.

Trop lente, ou en échec trois fois de suite, elle est mise de côté : un message le dit, sa carte dit pourquoi, et *Reprendre* la relance.

## Celles qui en demandent une autre

Une extension peut avoir besoin d'une autre. Si elle manque, si elle est trop ancienne ou désactivée, VYRON le dit avant d'installer quoi que ce soit ; quand un catalogue l'a, un bouton l'installe d'abord, puis revient à la vôtre. Deux extensions qui se demandent l'une l'autre sont refusées : seul leur auteur peut le corriger. Et avant d'en retirer une, VYRON nomme celles qui s'en servent ; elles restent, et leur carte dit ce qui leur manque.

Dans le catalogue, elles sont rangées en trois catégories : *Interface*, ce qui se voit, *Moteur*, ce qui travaille sur le texte, et *Plateforme*, ce qui joint un service.

## Son panneau

Une extension peut montrer un panneau à droite du code : une liste, un formulaire. Elle en demande la permission, et le panneau ne vient que si vous lancez une de ses commandes, ou *Voir son panneau* dans sa carte. VYRON le dessine, dans votre thème, toujours sous *Extension « … »* : quoi que dise un panneau, c'est l'extension qui parle, jamais VYRON. La croix le ferme.

## En écrire une

En Rust, [en Go](extension-in-go.md), ou en Rythme, où il n'y a rien à construire : deux fichiers dans un dossier suffisent. [Écrire une extension](write-an-extension.md) montre un exemple de chaque, ce qu'elle peut garder, et comment elle se lance toute seule ; [la signer](sign-an-extension.md) avant de la donner demande une commande.

Pour en demander une autre, ou choisir sa catégorie, son `extension.toml` le dit :

```toml
api = "1.7"
category = "engine"

[needs]
"nora.lists" = ">=1.2"
```

À gauche l'identifiant, à droite les versions qui conviennent. `category` vaut `ui`, `engine` ou `platform` ; sans elle, c'est ce que ses permissions disent : un service la met dans *Plateforme*, un panneau dans *Interface*. Une extension ne peut pas encore en appeler une autre : elle dit seulement qu'elle ne sert à rien sans elle.
