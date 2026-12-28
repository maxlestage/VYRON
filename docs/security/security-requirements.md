# VYRON : les exigences de sécurité

*Ce que VYRON doit respecter, domaine par domaine, et où il en est. Les domaines sont ceux de [la vision](../architecture/vision-plateforme.md) ; les menaces et leurs tests sont dans [le modèle de menaces](threat-model.md) (P1-09, 27/12/2026).*

Une exigence tenue l'est par un test. Une exigence qui attend dit quel point de [la feuille de route](../feuille-de-route-4.0.md) l'apporte ; d'ici là, VYRON ne prétend pas la tenir.

| Domaine | L'exigence | Aujourd'hui | Ce qui manque |
|---|---|---|---|
| Isolation | Une extension ne fait que ce qui lui est permis | Tenue : M-19, M-20 | |
| Isolation | Un agent travaille à l'écart du projet | En partie : une copie pour un agent externe (M-16), et pour une mission si vous le choisissez (M-34) ; ses commandes derrière [un mur](sandboxing.md) sous Linux et macOS (M-35) | Le mur sous Windows : P2-12 |
| Secrets | Masqués avant de partir, et gardés par le trousseau du système | Tenue : M-08, M-10, M-13 | |
| Secrets | Un fichier privé ne part pas sans vous | Tenue : M-09 | |
| Autorisation | Rien ne s'exécute dans un dossier que vous n'avez pas approuvé | Tenue : M-01, M-02, M-15 | |
| Autorisation | Une seule règle dit qui peut faire quoi, et quand vous êtes interrogé | Tenue : M-09, M-12, M-16 | Les rôles d'une équipe : phase 5 |
| Authentification | Des sessions courtes, que l'on peut retirer | Sans objet : VYRON n'a pas de compte. Le jeton d'un site Git s'oublie d'un clic | Les comptes : phase 5 |
| Réseau | Tout passe par un seul client, avec TLS et des certificats vérifiés | Tenue : M-10, M-27 | |
| Réseau | L'application de bureau marche sans serveur | Tenue : M-30 | |
| Builds | Une version se fabrique à part, avec des outils à empreinte fixe | En partie : actions figées, clé donnée à la seule publication (M-25). L'installateur de Rythme n'est pas encore figé | Les builds des projets, isolés : phase 3 |
| Intégrité | Mises à jour et catalogue signés, fichiers comparés à leur empreinte | Tenue : M-21 à M-23, M-67 | La signature de Windows et de macOS, à l'achat des certificats |
| Audit | Un journal des décisions sensibles, où une modification se voit | Tenue pour l'IA : M-37, [le journal de l'IA](../architecture/storage-architecture.md#le-journal-de-lia) | Les décisions d'une équipe : phase 5 |
| Récupération | Ce qu'un agent change se retrouve, même après une fermeture | Tenue : M-14 | |
| Récupération | Une mise à jour ratée laisse un VYRON, ou une extension, qui marche | Tenue : M-24, M-66 | |
| Confidentialité | Votre code reste chez vous ; aucune mesure d'usage | Tenue : M-08, M-09, M-29 | La synchronisation, sur demande : phase 5 |

## Avant d'ajouter quelque chose

1. **Cela lance un programme ?** Il passe par `process::run`, après la question de confiance.
2. **Cela écrit dans le projet ?** Il passe par la porte, `vyron_filesystem::Door`.
3. **Cela lit un fichier pour un modèle ou un agent ?** Il interroge la règle, `vyron_platform_core::permission`, et masque les secrets.
4. **Cela parle au réseau ?** Il se sert de `vyron-net`, et un jeton n'est donné qu'à son serveur.
5. **Cela garde un fichier ?** Il a [un contrat](../architecture/api-contracts.md), et rien de secret n'y va.
6. **Cela ouvre une nouvelle menace ?** Elle prend un numéro dans le modèle, avec son test.

Des tests lisent le code pour les points 1, 2, 3 et 5, et refusent un oubli. Les deux autres dépendent de qui relit.
