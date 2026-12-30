# Bases de données

[English](../en/databases.md) · **Français** · [Español](../es/databases.md) · [Tous les guides](../../../README.fr.md#guides)

*Outils › Database Studio* ouvre les bases du projet : les fichiers **SQLite** qu'il trouve et les adresses `postgres://`, `mysql://` ou `mariadb://` de ses fichiers `.env`, ou toute base que vous tapez.

## Regarder et modifier

- **Données** : les lignes par pages de 200, filtrées par un `WHERE`, triées par une colonne. Double-cliquez une cellule pour la changer, puis appliquez tout en une transaction ; le SQL s'affiche d'abord.
- **Structure** : colonnes, clés, index. **Relations** : les tables et leurs clés étrangères dessinées.
- **SQL** : plusieurs instructions, un historique, `Ctrl+Entrée` ; export en CSV, JSON ou `INSERT` ; le plan de la requête.
- L'**IA** écrit le SQL à partir d'une phrase, explique une requête, et dit quel index créer.

## Rester prudent

- **Lecture seule** est cochée au départ.
- `UPDATE` ou `DELETE` sans `WHERE`, `DROP` et `TRUNCATE` demandent confirmation.
- Les mots de passe sont masqués partout où une adresse s'affiche.
- La connexion est chiffrée dès que le serveur le peut ; son état réel s'affiche à côté de l'adresse. Vers un autre ordinateur, le certificat du serveur est vérifié par défaut : `?sslrootcert=autorite.pem` le vérifie avec votre autorité, `?sslmode=require` chiffre sans le vérifier. `?sslmode=verify-full` l'exige aussi sur votre machine.

## Regarder comment elle va

L'onglet *État* dit ce que la base occupe, table par table. Sur un serveur, il montre aussi qui est connecté, ce que chacun lance, depuis combien de temps et qui attend qui, puis les index que rien n'utilise. Regarder ne change rien.

- *Chercher ce qui est abîmé* vérifie un fichier SQLite ou les tables de MySQL et MariaDB.
- *Nettoyer* rend la place de ce qui a été supprimé et recompte les tables.
- *Arrêter sa requête* arrête ce que lance une autre connexion, sans la fermer. Il faut le droit de le faire sur le serveur.

Nettoyer et arrêter demandent deux clics, et *Lecture seule* décochée. Un index se retire avec un SQL que vous lisez avant de le lancer.

## Comparer et auditer

- **Comparer** confronte le schéma à une autre base et écrit le SQL de migration ; l'autre base n'est ouverte qu'en lecture seule.
- **Audit** trouve les données personnelles, les mots de passe en clair, les numéros de carte et les jetons stockés tels quels, avec la correction ; les valeurs restent masquées.
