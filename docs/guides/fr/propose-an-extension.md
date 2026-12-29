# Proposer une extension

[English](../en/propose-an-extension.md) · **Français** · [Español](../es/propose-an-extension.md) · [Tous les guides](../../../README.fr.md#guides)

Le catalogue que VYRON lit de lui-même accueille les extensions d'autres auteurs. Un programme vérifie ce que vous proposez, puis le propriétaire de VYRON le lit : rien n'y entre sans son accord.

Pour donner la vôtre sans attendre, [votre propre catalogue](first-extension.md#la-mettre-dans-un-catalogue) n'a besoin de personne.

## La préparer

1. [Écrivez-la](first-extension.md), et [signez-la](sign-an-extension.md) avec votre clé.
2. Mettez dans un seul dossier, nommé d'après son identifiant (`nora.mots`), ce que tout le monde reçoit, et rien d'autre : `extension.toml`, ce qu'elle lance, `README.md`, `LICENSE` et `extension.sig`.
3. Vérifiez-la comme le catalogue le fera :

```sh
vyron --check-extension nora.mots
```

La commande dit ce qui est à corriger, puis ce que regardera la personne qui l'accepte. Signez en dernier : un changement fait après se voit.

## Ce qui la laisse dehors

- **Un nom qui n'est pas à vous** : `vyron.`, le mot VYRON, ou le nom d'une extension déjà là.
- **Pas de signature, pas de licence, ou pas de README.md** qui dise ce qu'elle fait.
- **Un fichier qui n'en fait pas partie** : une clé, une note, un dossier.
- **Un caractère que personne ne voit** et qui change la lecture d'un texte.
- **Une commande qui échoue**, ne finit jamais ou prend trop de mémoire, sur un petit texte.
- **Un module sans sa source** : `README.md` donne une adresse `https://` où la lire et la reconstruire.
- **Une version déjà publiée avec d'autres fichiers**, plus ancienne, ou signée par une autre clé.

## La proposer

Ajoutez le dossier dans `extensions/community/` du [dépôt de VYRON](https://github.com/maxlestage/VYRON), par une demande de fusion. Les vérifications s'y lancent toutes seules. Le propriétaire lit ensuite ce qu'elle peut faire, sa source, et son service si elle en a un ; il accepte, ou dit pourquoi non.

Acceptée, elle entre dans le catalogue à sa prochaine signature. Une nouvelle version suit le même chemin, avec la même clé.

## Ensuite

Une extension qui se révèle mauvaise est retirée du catalogue, avec une raison que lisent ceux qui l'ont. Dites-le dès que vous le savez, par une demande de fusion sur `extensions/withdrawn.toml`.
