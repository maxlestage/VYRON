# VYRON — les fichiers gardés

*P3-16 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 28/12/2026. Le code : `crates/vyron-artifacts` (les versions et leur contenu), `crates/vyron-workflow` (le mot `keep`) et `crates/vyron-tools/src/workflows/shelf.rs` (la fenêtre).*

## Ce que cela change
Une construction écrit au même endroit chaque fois : le programme d'hier est perdu dès que celui d'aujourd'hui est fait. Une étape peut maintenant garder ce qu'elle fabrique. Chaque version reste, se compare à la précédente, se vérifie et se reprend.

```toml
[[workflow.step]]
id = "build"
run = "cargo build --release"
keep = ["target/release/boutique*", "!*.d"]
```

`keep` s'écrit comme `files` et `makes` ([les enchaînements](workflow-engine.md)) : des chemins du projet, un dossier, `*`, `**`, et `!` pour écarter.

## Quand une étape garde
- **Dès qu'elle a réussi, avant que la suivante parte** : une étape qui range ou efface ensuite n'y change rien.
- **Ce qui ne peut pas être gardé fait échouer l'étape.** Un nom qui ne mène à rien, un fichier illisible, un lien, un fichier qui change pendant la copie, plus de 1 000 fichiers ou de 2 Go : la fenêtre dit lequel, et rien ne part ensuite. Publier sans avoir gardé serait pire que s'arrêter.
- Une étape en échec ne garde rien. Une étape « inchangée » a toujours sa version : si vous l'aviez supprimée, elle est gardée de nouveau.

## Une version
Elle porte un nom calculé sur ce qu'elle contient : le chemin de chaque fichier, l'empreinte SHA-256 de son contenu, et s'il se lance. Un octet change, le nom change. Les mêmes fichiers faits deux fois sont **une seule version**, faite deux fois. Un contenu commun à plusieurs versions n'occupe la place qu'une fois.

## La fenêtre
*Outils › Enchaînements › Fichiers gardés*, ou *Voir les fichiers gardés* sous une étape.

| Geste | Ce qu'il fait |
|---|---|
| *Comparée à* | dit les fichiers nouveaux, retirés, changés et leur taille ; d'abord avec la version d'avant de la même étape |
| *Vérifier* | relit tout ce qui est gardé, puis dit si les fichiers du projet sont encore ceux-là |
| *Enregistrer une copie…* | rend le fichier, ou un dossier nouveau s'il y en a plusieurs |
| *Garder cette version* | la met à l'abri de tout nettoyage |
| *Supprimer* | après une question ; impossible pour une version que vous gardez |
| *Nettoyer* | après une question, ne laisse que la dernière version de chaque étape et celles que vous gardez |

## Un fichier modifié est refusé
Chaque contenu est relu et comparé à son empreinte quand il sort. S'il a changé ou manque, la version est refusée avec le nom du fichier, et rien n'est rendu, même en partie. Une fiche dont la liste a été changée ne correspond plus à son nom : elle est refusée aussi, et comptée en haut de la fenêtre, où *Les supprimer* les retire.

## Le ménage
VYRON garde les **dix** dernières versions de chaque étape, et retire les plus anciennes quand un projet dépasse **5 Go**. Il ne retire jamais :

- une version que vous gardez ;
- la dernière version d'une étape ;
- une fiche abîmée ou écrite par un VYRON plus récent : c'est peut-être une version que vous gardiez. Tant qu'il y en a une, aucun contenu n'est effacé.

## Où
Sur votre ordinateur, dans le dossier de VYRON : [ce qui est gardé, et où](../architecture/storage-architecture.md#les-fichiers-gardés). Rien ne part ailleurs. Une version supprimée ne se retrouve pas.

## Ce qui n'y est pas encore
- D'où vient un fichier : son commit, ses commandes, ses outils (P3-17).
- Une signature. L'empreinte montre un changement, pas son auteur : un programme qui a vos droits peut refaire une fiche entière, avec son nom.
- Les liens : un dossier qui en contient, comme une application macOS avec ses bibliothèques, est refusé. Gardez plutôt son archive.
