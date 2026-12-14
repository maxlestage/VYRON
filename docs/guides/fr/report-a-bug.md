# Signaler un bug

[English](../en/report-a-bug.md) · **Français** · [Español](../es/report-a-bug.md) · [Tous les guides](../../../README.fr.md#guides)

## Depuis VYRON

1. *Aide › Signaler un bug…*
2. Dites ce qui s'est passé, avec vos mots ; la première ligne devient le titre.
3. Cochez, si vous le souhaitez, les 40 dernières lignes du journal et le dernier rapport de plantage.
4. Lisez l'aperçu : c'est exactement ce qui sera envoyé.
5. *Ouvrir sur GitHub* ouvre un nouveau ticket dans votre navigateur, prêt à envoyer ; *Copier* met le rapport dans le presse-papiers.

VYRON n'envoie rien de lui-même. Aucun texte de vos fichiers n'est dans le rapport, et votre dossier personnel, votre nom d'utilisateur, les adresses e-mail et les clés sont masqués.

## Après un plantage

VYRON écrit un rapport de plantage et, au lancement suivant, le signale. Vos modifications non enregistrées reviennent. Le rapport est dans le dossier `logs` de VYRON, à côté de son journal.

## Sans VYRON

Ouvrez un ticket sur [GitHub](https://github.com/maxlestage/VYRON/issues/new) : ce que vous avez fait, ce que vous attendiez, ce qui s'est passé, et `vyron --version`.
