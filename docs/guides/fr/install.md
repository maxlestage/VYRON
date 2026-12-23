# Installer VYRON

[English](../en/install.md) · **Français** · [Español](../es/install.md) · [Tous les guides](../../../README.fr.md#guides)

VYRON fonctionne sous Linux (x86_64 et ARM), Windows et macOS (Apple silicon et Intel).

## Le télécharger

Les versions publiées seront sur la [page des releases](https://github.com/maxlestage/VYRON/releases), avec leurs notes et un fichier `SHA256SUMS` ; la première n'est pas encore sortie. En attendant, chaque passage du workflow `CI` sur GitHub porte les mêmes fichiers, dans ses Artifacts. Le nom de ces paquets d'essai contient aussi leur commit, c'est-à-dire l'état exact du code : `vyron_0.1.0-abc1234_amd64.deb`.

| Système | Fichier | Comment |
| --- | --- | --- |
| Debian, Ubuntu | `vyron_<version>_amd64.deb`, `_arm64.deb` | `sudo apt install ./vyron_….deb` |
| Fedora, openSUSE | `vyron-<version>-1.x86_64.rpm`, `.aarch64.rpm` | `sudo dnf install ./vyron-….rpm` |
| Tout Linux | `VYRON-<version>-x86_64.AppImage`, `-aarch64.AppImage` | `chmod +x`, puis l'ouvrir |
| macOS | `VYRON-<version>-arm64.dmg`, `-x86_64.dmg` | l'ouvrir, glisser VYRON dans Applications |
| Windows | `VYRON-<version>-x86_64.msi` | l'ouvrir ; VYRON arrive dans le menu Démarrer |

Le programme seul y est aussi (`.tar.gz`, ou `.zip` pour Windows). Linux demande glibc 2.39 ou plus récente (Ubuntu 24.04, Debian 13, Fedora 40 et suivantes).

## La première ouverture

Les installateurs ne sont pas encore signés :

- **macOS** refuse d'abord d'ouvrir VYRON : *Réglages Système › Confidentialité et sécurité › Ouvrir quand même*, ou `xattr -cr /Applications/VYRON.app`.
- **Windows** peut afficher SmartScreen : *Informations complémentaires*, puis *Exécuter quand même*.

## Mettre à jour et désinstaller

VYRON cherche lui-même une nouvelle version au démarrage, puis une fois par jour (Préférences › Mises à jour pour l'arrêter ou recevoir aussi les préversions), et la propose dans la barre d'état ; Aide › Rechercher une mise à jour… le fait tout de suite. Rien n'est téléchargé ni installé sans votre accord.

La liste des fichiers d'une version est signée par la clé de VYRON et chaque fichier est contrôlé (SHA-256) avant d'être installé : une version signée par une autre clé n'est pas proposée. Le programme d'une archive ou une AppImage est remplacé, puis VYRON redémarre ; pour un `.dmg`, un `.msi`, un `.deb` ou un `.rpm`, le nouvel installateur est téléchargé dans Téléchargements et s'ouvre. Fermez alors VYRON avant de terminer l'installation.

Cette liste expire un an après sa signature : une version dont la liste a expiré n'est pas proposée, téléchargez alors VYRON depuis son site.

Un paquet plus récent peut aussi s'installer à la main, de la même façon que le premier. *Aide › À propos de VYRON*, ou `vyron --version`, indique celui que vous avez : la version, le commit et sa date. Pour le retirer : `sudo apt remove vyron`, `sudo dnf remove vyron`, Paramètres › Applications sous Windows, ou la corbeille sous macOS.

Vos réglages restent dans leur dossier (`~/.config/vyron` sous Linux, `~/Library/Application Support/dev.vyron.VYRON` sous macOS).

## Les versions

VYRON est numéroté `0.x` jusqu'à la 1.0. Une version avec un `-` (`0.3.0-beta.1`) est une préversion ; la version stable qui suit la remplace. Une préversion se voit proposer les suivantes du même numéro, puis la version stable.
