# Demandes de fusion

[English](../en/merge-requests.md) · **Français** · [Español](../es/merge-requests.md) · [Tous les guides](../../../README.fr.md#guides)

Une demande de fusion (*pull request* sur GitHub) propose une branche au projet, et on en parle avant qu'elle n'y entre. *Outils › Demandes de fusion* le fait dans VYRON, pour un projet sur GitHub, GitLab, Gitea ou Forgejo, sur les sites publics ou sur un serveur à vous.

## En lire une

La liste montre celles qui attendent, la dernière à avoir bougé en premier. Ouvrez-en une : sa discussion, puis ses fichiers. Un fichier montre chaque ligne retirée et ajoutée, avec ce qui a été dit à cette ligne. Un commentaire sur une ligne qui a changé depuis est à la fin de son fichier, marqué *sur une version d'avant*.

Un projet public se lit sans compte. Un projet privé, et toute réponse, demandent [votre compte](git.md) du site.

## Répondre

- **Une ligne** : cliquez dessus, et écrivez. Votre texte part aussitôt sur le site, sous votre nom.
- **Une discussion** : *Répondre*, en dessous.
- **Le tout** : *Donner votre avis*, puis *Approuver*, *Demander des changements* ou *Commenter seulement*. GitLab ne permet pas de demander des changements depuis l'extérieur : il n'y a que les deux autres. Sur votre propre demande, vous pouvez seulement commenter.

Ce que vous dites vaut pour le commit que vous avez lu. Si quelqu'un en a ajouté depuis, le site refuse, rien n'est fait en votre nom, et votre texte reste dans la fenêtre.

## Fusionner

*Fusionner…* demande d'abord, et nomme la branche d'arrivée. *En un seul commit* réunit les commits en un. Les règles du projet restent celles du site : VYRON ne contourne pas une approbation ou une vérification qui manque.

## Proposer la vôtre

1. Travaillez sur [une branche](git.md) à vous, validez, et publiez-la.
2. Dans la liste, *Proposer* montre le nom de votre branche. Donnez un titre, dites ce qu'elle change et pourquoi.
3. Cochez *Brouillon* tant qu'elle n'est pas finie.

## Ce que peut votre jeton

Celui que VYRON vous fait créer pour vos projets les liste et publie. Les demandes prennent un droit de plus, seulement si vous vous en servez ; ajoutez-le sur la page de votre jeton :

| Site | Pour lire | Pour répondre, proposer et fusionner |
|---|---|---|
| GitHub | Pull requests : Read-only | Pull requests, et Contents pour fusionner : Read and write |
| GitLab | `read_api` | `api` |
| Gitea, Forgejo | `read:repository`, `read:issue` | `write:repository`, `write:issue` |

## Pas encore là

Bitbucket et Azure DevOps, choisir qui relit, et régler une discussion : leur page sur le site le fait.
