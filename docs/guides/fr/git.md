# Travailler avec Git

[English](../en/git.md) · **Français** · [Español](../es/git.md) · [Tous les guides](../../../README.fr.md#guides)

VYRON utilise le `git` de votre ordinateur, avec vos identifiants. Un dossier sans dépôt se voit proposer d'en créer un.

## Voir les modifications

- Dans la marge, du vert pour les lignes ajoutées, du bleu pour les lignes modifiées, une marque rouge pour les lignes retirées. Un clic montre les anciennes lignes, les remet, ou **indexe cette modification seule**.
- Au bout de la ligne du curseur : qui l'a modifiée en dernier, quand, et pourquoi.
- Dans l'explorateur, une lettre pour chaque fichier modifié (M, A, U, D).

## Valider

`Ctrl+Maj+G` ouvre la vue Git : `+` indexe, `−` retire de l'index. Écrivez le message, `Ctrl+Entrée` valide. Le bouton ✦ à côté de *Valider* écrit le message avec l'IA, dans le style de vos derniers commits.

## Branches et synchronisation

Un clic sur la branche dans la barre d'état liste les branches ; tapez un nouveau nom pour en créer une. Récupérer, tirer et pousser sont en tête de la vue Git.

## Mettre de côté, regarder en arrière

- La case en tête des modifications les met de côté (`git stash`) ; *Mis de côté* les réapplique.
- *Git : historique du dépôt* dessine les commits en graphe. Depuis un commit : créer une branche, l'annuler, l'appliquer ici (cherry-pick), ou *Rebase depuis ici…*.
- `Ctrl+Alt+T` montre l'histoire d'un fichier, commits Git et enregistrements locaux, pour comparer ou remettre une ancienne version.
- *Git : copier le lien des lignes* donne un lien GitHub (GitLab, Bitbucket…) vers les lignes sélectionnées.

## Les conflits

Après une fusion ou un rebase, chaque conflit est coloré, et une barre garde un côté, l'autre, les deux, ou demande à l'IA. Un bandeau dit ce que git est en train de faire : *Continuer*, *Passer ce commit* ou *Abandonner*.

## Plusieurs branches à la fois

`Ctrl+Alt+W` (*Parallel Workspaces*) garde plusieurs branches ouvertes côte à côte, chacune dans son dossier avec ses onglets.
