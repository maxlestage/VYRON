# VYRON : qui est qui

*Comment VYRON sait qui écrit, ce qui le prouve et ce qui ne le prouve pas (P5-01, 29/12/2026).*

VYRON n'a pas de compte à lui. Il ne demande pas qui vous êtes pour ouvrir un projet, et rien n'en part pour le savoir.

## Les noms d'aujourd'hui

| Où | Le nom qu'on y lit | Ce qui le prouve |
|---|---|---|
| Un commit, une ligne annotée | celui que son auteur a donné à Git | rien, sauf une signature |
| Un commit signé | le même | sa signature : VYRON la vérifie et la montre |
| Une note de Project Memory, une réponse | celui de Git, à ce moment | le commit qui l'a apportée |
| Une demande de fusion, un avis | le compte du site | le site, qui a demandé un mot de passe ou une clé |
| Une extension | son auteur, tel qu'il se nomme | sa clé : une suite signée par une autre clé est refusée |
| Un artefact, une version livrée | le commit d'où il vient | sa provenance, et sa signature |

## La règle

**Un nom ne donne jamais un droit.** Il est montré, il sert à dire ce qui est nouveau, et rien ne se décide dessus. Les droits viennent de ce qui est prouvé :

- écrire dans le projet : le site Git, qui connaît votre compte ;
- approuver et fusionner : le site Git, avec ses règles ; VYRON envoie votre demande et accepte son refus ;
- lancer quelque chose sur votre ordinateur : vous, à cet ordinateur ([les permissions](../ai/permissions.md)).

Un nom écrit dans `.vyron/memory.json` peut donc être faux, comme celui d'un commit. Qui en doute lit le commit qui l'a apporté.

## Les comptes des sites

Un compte est un site, un nom et un jeton. Le jeton est dans le trousseau du système ; il ne part que vers ce site, et n'est ni affiché ni journalisé. Le guide [Git](../guides/fr/git.md) dit comment le connecter et le retirer. Un jeton retiré sur le site cesse de marcher aussitôt : VYRON le dit, et ne réessaie pas en silence.

## Avec le serveur

Le serveur de la phase 6 aura besoin de reconnaître une personne lui-même. Ce qui est retenu pour lui :

- une personne a un identifiant tiré au hasard, qui ne dit rien d'elle et ne change pas quand son nom change ;
- chaque appareil a sa propre clé, gardée dans son trousseau : on peut en retirer un sans toucher aux autres ;
- connaître un identifiant ne donne jamais un droit, et chaque demande est vérifiée par le serveur ;
- un accès retiré l'est aussitôt, pour les liaisons déjà ouvertes aussi.
