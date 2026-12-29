# Travailler en équipe

[English](../en/team.md) · **Français** · [Español](../es/team.md) · [Tous les guides](../../../README.fr.md#guides)

Plusieurs personnes sur un projet partagent déjà son code, ses notes et ses règles par [Git](git.md), et en parlent dans [les demandes de fusion](merge-requests.md). Un serveur à vous ajoute ce que Git ne porte pas : qui est là maintenant, et les notes au moment où elles s'écrivent.

VYRON n'en a pas besoin. Personne d'autre que votre équipe ne le fait tourner, et rien n'y va avant que vous ne le disiez.

## Quelqu'un fait tourner le serveur

`vyron-server` est un programme à part, pour un ordinateur qui reste allumé.

```sh
vyron-server init notre-serveur "La boutique"
vyron-server serve notre-serveur
```

`init` affiche la première invitation. Le serveur ne répond qu'à son propre ordinateur tant qu'il n'a pas de certificat : [comment l'ouvrir à une équipe](../../platform/server.md).

## Le rejoindre

*Outils › Équipe*, puis l'adresse du serveur, l'invitation, votre nom et celui de cet ordinateur. Il n'y a pas de mot de passe : votre ordinateur garde une clé dans le trousseau du système.

Créez ensuite une équipe, et invitez les autres. Une invitation sert une fois, pendant une semaine : envoyez-la par un moyen sûr.

| | Lit | Écrit | Décide qui est là |
|---|---|---|---|
| Invité | oui | non | non |
| Membre | oui | oui | non |
| Propriétaire | oui | oui | oui |

## Partager un projet

Ouvrez-le, puis *Le partager avec…* dans la même fenêtre. Chez les autres, *Ouvrir avec…* le propose tout seul quand leur projet a la même adresse Git.

- **Qui est là** se voit dans la barre d'état.
- **Le fichier que vous regardez** n'est dit que si vous le cochez, et jamais celui qui garde des secrets.
- **Les notes** de *Project Memory* se réunissent au moment où elles s'écrivent. Quand deux personnes changent la même, les deux textes restent. Elles restent aussi dans Git, pour qui n'utilise pas le serveur.

*Ne plus partager ici* y met fin pour vous seul.

## Les fichiers fabriqués

Quand le projet est partagé, la fenêtre *Équipe* montre les fichiers que [vos enchaînements](../../platform/workflow-engine.md) ont gardés. *Envoyer à l'équipe* les met sur le serveur, avec leur commit et leurs commandes ; *Récupérer* les met parmi vos versions, vérifiés. Rien ne part ni n'arrive tout seul.

## Les tâches

Une note de *Project Memory* peut être à faire : cochez *À faire* et dites par qui. Le filtre *À faire* les réunit, *C'est fait* les règle, et la première page de la console montre les vôtres.

## Un ordinateur qui travaille pour l'équipe

Un propriétaire ajoute un exécuteur dans la fenêtre *Équipe* : un ordinateur qui lance vos enchaînements à votre place. *Lancer là-bas* lui donne le projet au commit où vous en êtes, s'il est déjà envoyé ; ses étapes, ce qu'elles écrivent et ce qu'elles fabriquent se lisent dans la même fenêtre. Il ne prend que les projets que son propriétaire a nommés, et jamais un déploiement : [le mettre en route](../../platform/server.md#les-exécuteurs).

## Sans connexion

Tout continue. VYRON réessaie tout seul : ce que vous avez écrit part à ce moment-là, et ce que vous avez manqué arrive une fois.

## Depuis un téléphone

*Ouvrir la console*, en bas de la fenêtre *Équipe*, donne une adresse et un code. Dans n'importe quel navigateur, on voit les projets, qui y est, et les notes ; on y répond, et un propriétaire y invite ou retire quelqu'un. Le code sert une fois, pendant cinq minutes. *Ajouter à l'écran d'accueil*, dans le menu du navigateur, en fait une application du téléphone, sans passer par un magasin.

Cochez *Ma console montre ce qui tourne ici, et j'y réponds* : la page *Votre travail* montre alors, à vous seul, vos agents et vos enchaînements. Vous y lisez ce qu'ils demandent et ce qu'ils changent, vous refusez, arrêtez, ou autorisez une commande une fois. Ce qui pourrait se perdre se décide sur l'ordinateur. Qui fait tourner le serveur pourrait répondre à votre place, dans ces limites : [les détails](../../platform/server.md#votre-travail-de-loin).

## Un ordinateur perdu, quelqu'un qui part

*Vos ordinateurs sur ce serveur* en retire un : il est coupé aussitôt. Un propriétaire retire quelqu'un de l'équipe de la même façon. Ce que la personne a écrit reste.

## Pas encore là

Plusieurs curseurs dans le même fichier. Pour cela, partagez une branche.
