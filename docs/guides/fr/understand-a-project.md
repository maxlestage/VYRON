# Comprendre un projet

[English](../en/understand-a-project.md) · **Français** · [Español](../es/understand-a-project.md) · [Tous les guides](../../../README.fr.md#guides)

Ces outils lisent le projet sur votre ordinateur. Ils sont dans le menu *Outils* et la palette.

## Par où commencer

*Outils › Santé du projet* résume tout, dans l'ordre où le traiter : des secrets laissés dans le code, des dépendances avec une faille connue, des tests en échec, des fichiers que plus personne de présent ne connaît… Chaque étape nomme ses fichiers, ouvre son outil, et une note de A à E résume l'ensemble.

## Le code et son histoire

| Outil | Touche | Ce qu'il montre |
| --- | --- | --- |
| Code Timeline | `Ctrl+Alt+T` | chaque version d'un fichier, depuis Git et vos enregistrements |
| Hotspots | | les fichiers à la fois gros et souvent modifiés |
| Knowledge Map | `Ctrl+Alt+H` | qui connaît quel code, et le bus factor |
| Project Graph | `Ctrl+Alt+P` | les fichiers et leurs imports, avec les cycles |
| Code Radar | `Ctrl+Alt+R` | les `TODO` et `FIXME` avec leur âge, et les secrets oubliés |
| Repo Weight | | ce qui alourdit le dépôt, et quoi faire |

## Dépendances et compilations

- *Dependency Guardian* (`Ctrl+Alt+G`) : chaque dépendance, sa dernière version et ses failles connues ; *Exporter le SBOM* écrit un fichier CycloneDX.
- *Visual Pipeline* : la CI du projet dessinée en graphe, avec son dernier passage sur GitHub.
- *Changelog Writer* (`Ctrl+Alt+Y`) : les commits depuis la dernière étiquette, rangés en journal des modifications.

## Partager ce que vous savez

- *Project Memory* (`Ctrl+Alt+M`) : notes et décisions, pour le projet ou épinglées à une ligne (`Ctrl+Alt+K`), gardées dans `.vyron/memory.json`. L'assistant les lit.
- *Code Tours* (`Ctrl+Alt+O`) : une visite du code, pas à pas, gardée dans `.tours/`.
- *Work Journal* (`Ctrl+Alt+A`) : vos journées, gardées sur votre ordinateur ; le point du matin est écrit pour vous.
