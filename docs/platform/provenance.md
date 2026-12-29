# D'où vient un fichier publié

*P8-04 de [la feuille de route 4.0](../feuille-de-route-4.0.md), 29/12/2026. Le code : `crates/vyron-artifacts/src/provenance.rs` (écrire et lire), `crates/vyron-tools/src/changelog_writer/page/origin.rs` (la page d'une version) et `crates/vyron-security-toolkit/src/download.rs` (la vérification).*

**Les fichiers publiés par VYRON donnent l'adresse de cette page. Elle ne change pas de place, et ses titres non plus.**

## Ce que cela change
Un fichier téléchargé ne dit pas de quel code il vient. `provenance.jsonl`, posé à côté, le dit : le dépôt, le commit, les commandes, les outils et le système. Celui qui télécharge peut comparer avec le code, ou refaire le fichier.

## Quand VYRON le propose
Dans la page d'une version ([Git](../guides/fr/git.md)), quand un fichier joint a été **fait et gardé par une étape d'enchaînement** (`keep`, [les fichiers gardés](artifacts.md)). VYRON le reconnaît à son contenu, quel que soit son nom, et écrit dessous l'étape et le commit. Il avertit si :

- ce commit n'est pas celui de l'étiquette ;
- des fichiers du projet n'étaient pas dans ce commit ;
- le commit est inconnu.

La case est vide au départ. En passant dessus, on lit ce que les autres liront. Un fichier que VYRON n'a pas vu fabriquer est nommé : la provenance n'en dira rien.

## Ce qui est écrit, et ce qui ne l'est pas
- Les secrets d'une commande sont masqués, et votre dossier personnel devient `~`.
- Les fichiers absents du commit sont comptés, jamais nommés.
- D'un outil appelé par son chemin, seul le nom est écrit.

## Ce qu'il prouve
Rien à lui seul : n'importe qui peut l'écrire. Il est dans la liste `SHA256SUMS`, et la signature de cette liste vaut pour lui. *Security Toolkit › Empreintes* le lit à côté d'un fichier téléchargé et dit ce qu'il vaut : signé par quelqu'un que vous connaissez, signé par personne, ou changé depuis.

## La forme
Une ligne par fabrication, dans un format que d'autres outils lisent : une déclaration [in-toto v1](https://github.com/in-toto/attestation/blob/main/spec/v1/statement.md) qui porte une [provenance SLSA](https://slsa.dev/spec/v1.2/build-provenance) (`https://slsa.dev/provenance/v1`). Elle répond à ce que demande le premier niveau de SLSA, pas aux suivants : la construction a lieu sur l'ordinateur d'une personne. Elle n'est pas dans une enveloppe DSSE : les outils qui en attendent une ne la vérifient pas.

## Construction v1
`buildType` = cette page, `#construction-v1`. Une étape d'un enchaînement de VYRON ([le moteur](workflow-engine.md)), lancée depuis le dossier du projet.

| Champ | Ce qu'il dit |
|---|---|
| `externalParameters.workflow`, `.step` | l'enchaînement et l'étape qui ont fait les fichiers |
| `externalParameters.commands` | dans l'ordre, les commandes des étapes dont elle dépend, puis la sienne : `step` et `command` |
| `internalParameters.system` | le système et le processeur, ou le conteneur |
| `internalParameters.uncommittedFiles` | combien de fichiers du projet n'étaient pas dans le commit |
| `resolvedDependencies` | le dépôt (`git+https://…`) et son commit (`gitCommit`) ; vide si le commit est inconnu |

Pour refaire les fichiers : prendre ce commit, puis lancer ces commandes dans cet ordre.

## Constructeur local
`builder.id` = cette page, `#constructeur-local`. VYRON, sur l'ordinateur de la personne qui publie. Cette personne peut tout changer : ne le croyez pas plus qu'elle. `builder.version` donne la version de VYRON, puis celle de chaque outil que les commandes nomment (vide quand elle n'est pas connue).

## Ce qui reste
- Les paquets faits par l'intégration continue d'un serveur ne sont pas décrits ici : ils ont la provenance de ce serveur.
- Les attestations dans une enveloppe DSSE ne sont pas lues.
