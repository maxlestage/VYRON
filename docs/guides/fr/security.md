# Vérifier la sécurité

[English](../en/security.md) · **Français** · [Español](../es/security.md) · [Tous les guides](../../../README.fr.md#guides)

Ces outils sont du côté de la défense : ils regardent votre propre code et vos propres sites, et expliquent comment corriger, jamais comment attaquer. Ne vérifiez qu'un site ou une machine que vous gérez ou que vous avez le droit de tester.

## Votre code

- *Outils › Security Scanner* : injections, XSS, cryptographie faible, certificats non vérifiés, réglages risqués de Docker, Kubernetes, Terraform et GitHub Actions. Chaque constat donne sa CWE et la façon de corriger ; le rapport s'enregistre en SARIF.
- *Outils › Secret History* : les clés et jetons de **chaque commit** de l'historique, même supprimés depuis : il faut les révoquer.
- *Code Radar* (`Ctrl+Alt+R`), dans son onglet des secrets : les clés et mots de passe présents dans le code aujourd'hui.
- *Outils › Threat Model* : l'IA écrit un modèle de menaces STRIDE du projet, secrets masqués.
- *Dependency Guardian* (`Ctrl+Alt+G`) : les failles connues des dépendances.

## Vos sites

- *Outils › Web Security Check* : HTTPS, HSTS, CSP, CORS et cookies d'une page, une note, et la configuration qui corrige pour nginx, Apache, Caddy ou Express.
- *Outils › Security Lab* : parcourt les pages de votre site (GET seulement) et liste les fuites, les protections absentes et les fichiers qui ne devraient pas être publics.

## Les vérifications du quotidien

*Outils › Security Toolkit* rassemble ports, certificats TLS, enregistrements DNS et e-mail (SPF, DMARC, DKIM), sous-domaines, solidité et fuite des mots de passe, empreintes, en-têtes d'e-mail, clés et certificats, et traces d'attaque dans les journaux d'un serveur, avec les règles de pare-feu qui les bloquent. *Outils › Decoder* retire les couches d'un texte encodé et lit les JSON Web Tokens.

## Un fichier que vous avez téléchargé

*Security Toolkit › Empreintes › Choisir un fichier…* calcule ses sommes de contrôle, puis lit ce que son auteur donne avec lui, posé dans le même dossier :

- la liste des empreintes (`SHA256SUMS`, `checksums.txt`, `fichier.zip.sha256`) : elle dit si le fichier est arrivé entier ;
- la signature (`.sig`, `.asc`) du fichier ou de la liste : elle dit de qui il est, si vous avez accepté sa clé ;
- `provenance.jsonl`, s'il y est : il dit de quel commit et par quelles commandes le fichier a été fait.

VYRON ne cherche aucune clé sur Internet et n'en accepte aucune à votre place. Comparez celle qu'il affiche avec celle que l'auteur publie, puis :

- **OpenPGP** : `gpg --import cle.asc`, puis `gpg --lsign-key` et le nom de la clé ;
- **SSH** : une ligne `nora@example.com ssh-ed25519 AAAA…` dans le fichier que nomme `gpg.ssh.allowedSignersFile`, dans les réglages de Git de votre compte.

## Pas pour vous ?

Désactivez `layout.security_tools` : ces outils quittent les menus et la palette.
