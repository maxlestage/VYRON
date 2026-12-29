# Quand et comment publier une version

Publier reste le geste du propriétaire. Cette page dit ce qui doit être vrai avant, ce qu'il fait, et quoi faire si cela échoue.

## Avant

- [ ] La CI est verte sur ce commit, macOS compris.
- [ ] Le workflow **Rehearsal** est vert sur ce commit, ou sur un commit depuis lequel aucun des fichiers listés en tête de `.github/workflows/rehearsal.yml` n'a changé. Dans le doute, il se relance à la main (« Run workflow ») : une version A s'est installée puis est devenue la version B sur les trois systèmes.
- [ ] Aucun problème critique connu dans les parcours principaux.
- [ ] Les notes, sous `## Unreleased` dans `CHANGELOG.md`, sont écrites en français, en anglais et en espagnol, et relues par quelqu'un qui ne les a pas écrites.
- [ ] Leurs avertissements disent encore vrai. Chacun part ou change avec son point de la feuille de route : les faux serveurs (P0-01), ce que l'agent change et qu'on ne peut plus annuler, ce que change une commande (P0-05), les agents externes essayés avec un modèle imité (P0-11), l'équipe essayée sur un seul ordinateur (P6-01).
- [ ] La licence dit qui a le droit d'utiliser VYRON (question 3 de la [feuille de route](../feuille-de-route-4.0.md)).
- [ ] Sur GitHub, dans Settings › Environments › `release` : le secret `VYRON_UPDATE_KEY` est là, une relecture est obligatoire, et seules les étiquettes `v*` y ont accès.

## Le numéro

Toujours au-dessus de celui de `Cargo.toml` : un VYRON ne se voit proposer que plus récent que lui. `scripts/release.sh` refuse un autre numéro. Les paquets d'essai disent `0.1.0` ; la première version est donc `0.2.0-beta.1`.

Un paquet d'essai réglé sur « Stable » ne se voit pas proposer une préversion. On l'installe par-dessus à la main, ou l'on choisit « Préversions » dans les préférences.

## Publier

1. `scripts/release.sh 0.2.0-beta.1`, puis relire `CHANGELOG.md`.
2. Les commandes que le script affiche : le commit, l'étiquette, l'envoi. L'envoi de l'étiquette publie.
3. Approuver le job `release` sur GitHub.
4. Vérifier la page de la version : 28 fichiers, les notes, la mention « Pre-release » pour une préversion.
5. Installer un paquet téléchargé depuis cette page, sur un système au moins.

Le même jour, corriger ce qui dit qu'aucune version n'est encore sortie : les trois README, les trois guides `install.md`, `site/contenu.ry` et son test dans `site/tests/site_test.ry`.

## Si cela échoue

- **Une machine manque ou un job échoue par hasard** : relancer les jobs en échec depuis la même exécution. Rien n'est publié tant que tout n'est pas passé.
- **Il faut corriger le code** : prendre le numéro suivant. Une étiquette publiée ne change jamais de commit.
- **Un défaut grave après la publication** : publier la version suivante. VYRON ne revient jamais à une version plus ancienne.
- **La clé est perdue ou volée** : signer avec la clé de secours, dans une version qui retire l'ancienne de `TRUSTED_KEYS`.

## Répéter chez soi

La répétition se joue aussi sur un ordinateur Linux, sans rien y installer : le programme et l'AppImage se remplacent dans un dossier temporaire. Elle essaie le dernier commit.

```sh
export PROFILE=dev       # plus rapide à compiler ; sans lui, comme une vraie version
scripts/rehearsal.sh sources /tmp/versions
scripts/rehearsal.sh build /tmp/versions host /tmp/repetition
scripts/rehearsal.sh try exe /tmp/repetition /tmp/versions/B/notes.md /tmp/exe.md
scripts/rehearsal.sh try appimage /tmp/repetition /tmp/versions/B/notes.md /tmp/appimage.md
```

Les programmes de la répétition ne sont pas des éditeurs : ils n'ouvrent aucune fenêtre, n'acceptent qu'une clé faite pour l'essai et ne parlent qu'à un site de cet ordinateur. Les autres façons d'installer (`deb`, `rpm`, `dmg`, `msi`) changent l'ordinateur : elles ne tournent que sur les machines de GitHub.

## Ce que la répétition ne prouve pas

- Le bouton « Redémarrer maintenant » : la répétition ouvre elle-même le programme remplacé.
- La fenêtre de l'installateur, qu'une personne doit suivre elle-même : la répétition installe sans fenêtre.
- L'avertissement de macOS et de Windows à la première ouverture.
- Linux sur ARM et les Mac Intel : leurs fichiers sont vérifiés, leur mise à jour n'est pas jouée.
- La dernière commande, qui crée la version sur GitHub.
