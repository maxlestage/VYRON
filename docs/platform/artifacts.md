# VYRON — les fichiers gardés

*P3-16 et P3-17 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 28/12/2026. Le code : `crates/vyron-artifacts` (les versions et leur contenu), `crates/vyron-workflow` (le mot `keep`) et `crates/vyron-tools/src/workflows/shelf.rs` (la fenêtre). D'où vient une version : `vyron-artifacts/src/origin.rs`, `vyron-workflow/src/origin.rs` et `again.rs`.*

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
| *Refaire pour comparer* | refait la version à partir de sa fiche, à part, et dit si c'est la même |
| *Enregistrer une copie…* | rend le fichier, ou un dossier nouveau s'il y en a plusieurs |
| *Garder cette version* | la met à l'abri de tout nettoyage |
| *Supprimer* | après une question ; impossible pour une version que vous gardez |
| *Nettoyer* | après une question, ne laisse que la dernière version de chaque étape et celles que vous gardez |

## D'où vient une version
Sa fiche dit, chaque fois qu'elle a été faite :

- **le commit** du projet, et les fichiers qui n'y étaient pas enregistrés, changés ou nouveaux (les cinquante premiers, et combien en tout). Ce que l'étape fabrique n'est pas compté, ni ce que Git ignore. Si le commit a changé pendant l'étape, il est dit inconnu ;
- **les commandes** qui y ont mené : celles des étapes dont elle dépend et qui ont réussi, puis la sienne ;
- **les outils** que ces commandes nomment, avec leur version. VYRON la demande à ceux qu'il connaît (compilateurs, Node, Python, Go, Java…), sans les laisser rien télécharger. Il ne lance pas les autres pour voir : il note l'empreinte de leur programme ;
- **le système** et le type d'ordinateur.

Un outil appelé par un autre, comme l'assembleur du compilateur ou un programme lancé par un script, n'est pas vu. Une version gardée avant le 28/12/2026 n'a pas de fiche d'origine : la fenêtre le dit.

## Refaire pour comparer
VYRON copie le projet **comme il était à ce commit**, dans son propre dossier, et y relance l'étape, telle que `vyron.workflow.toml` la décrivait alors. Puis il compare les fichiers. Votre projet ne change pas, rien n'est ajouté à ce qui est gardé, et la copie est effacée à la fin.

- **« Exactement la même »** : le commit et les commandes suffisent à la refaire, octet pour octet.
- **« Différente »** : la fenêtre nomme les fichiers qui changent, puis ce qui n'était pas pareil : des fichiers non enregistrés, une autre commande, une autre version d'un outil, un autre système. Si tout était pareil, l'étape écrit sans doute la date, un nombre au hasard ou le dossier où elle travaille.
- **L'étape est d'abord refaite seule.** Si elle échoue, elle est refaite après celles dont elle dépend. Si elle réussit mais donne autre chose, un bouton propose de refaire aussi les étapes d'avant : elle a pu lire ce qu'elles avaient fabriqué.
- **Ce qui n'est pas refait** : une étape qui demande votre accord ou une clé, car elle peut publier ou signer. La fenêtre le dit. Les étapes d'avant qui sont dans ce cas sont laissées de côté.

Une étape qui télécharge ses bibliothèques le fait de nouveau. Un dossier non approuvé ne refait rien. Git n'y lance pas les programmes du projet, ni ne télécharge quoi que ce soit : si le commit n'est plus sur votre ordinateur, elle ne peut pas être refaite.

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
- Une signature. L'empreinte montre un changement des fichiers, pas son auteur : un programme qui a vos droits peut refaire une fiche entière, ou changer ce qu'elle dit de son origine. *Refaire pour comparer* le montre.
- Les liens : un dossier qui en contient, comme une application macOS avec ses bibliothèques, est refusé. Gardez plutôt son archive.
