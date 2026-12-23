# Travailler avec l'IA

[English](../en/ai.md) · **Français** · [Español](../es/ai.md) · [Tous les guides](../../../README.fr.md#guides)

Rien n'est envoyé tant que vous ne le demandez pas, et vous choisissez où.

## Choisir un modèle

L'élément IA de la barre d'état (ou l'écran d'accueil) choisit le fournisseur :

- **gratuit et sans clé** pour commencer (Pollinations) ;
- **sur votre ordinateur** : Ollama ou LM Studio, rien n'en sort ; les modèles Ollama se téléchargent depuis le même menu ;
- **une vingtaine de fournisseurs** (OpenRouter, Groq, Gemini, Mistral, Anthropic, OpenAI, DeepSeek…) ou tout serveur compatible OpenAI.

Une clé collée dans les réglages est gardée dans le trousseau du système, jamais dans le fichier de réglages. *Enregistrer et tester* la vérifie. Elle ne part jamais en clair (`http://`) vers un autre ordinateur : seulement en `https`, ou vers un modèle de votre machine.

## Vos secrets

Les mots de passe, clés et jetons que VYRON reconnaît sont masqués dans tout ce que VYRON envoie à un modèle, et remis à leur place dans une modification, une traduction ou une suggestion de code. Un secret que VYRON ne reconnaît pas partirait tel quel : relisez ce que vous envoyez. Un fichier privé (`.env`, clé) ne part chez un fournisseur en ligne qu'avec votre accord, et les suggestions n'y apparaissent pas.

## Demander

- `Ctrl+L` ouvre l'assistant. La sélection, ou le fichier et la ligne du curseur, accompagne la question.
- `@` nomme un fichier, `@selection`, `@problems`, `@diff`, `@terminal`, ou ce que savent les outils du projet : `@hotspots`, `@experts`, `@tests`, `@historique`…
- Les règles du projet (`AGENTS.md`, `.vyron/rules.md`, `.cursorrules`…) accompagnent chaque question.

## Modifier le code

- `Ctrl+Maj+I` (*Modifier avec l'assistant*) : dites quoi changer ; la modification s'affiche ligne par ligne, `Ctrl+Entrée` l'accepte, `Échap` la refuse.
- Le ✦ devant un problème de *Problèmes* le corrige avec l'IA.
- Un clic droit : expliquer, documenter, écrire des tests, rendre plus rapide ou plus simple, traduire dans un autre langage.
- *Activer ou couper les suggestions de l'IA* propose la suite, en gris ; `Tab` la prend.

## Laisser travailler l'agent

L'interrupteur *Agent* près de la question lui confie une tâche. Il lit, cherche et modifie le projet, ne lance une commande qu'avec votre accord, prouve une correction par les tests avant et après, et liste chaque fichier modifié : gardez-les ou annulez-les. Avec *Relire d'abord*, il n'écrit rien tant que vous n'avez pas accepté chaque morceau.

Il demande aussi avant de toucher à un fichier dont le contenu s'exécutera : un script, un fichier de build et ceux de l'intégration continue (GitHub Actions, GitLab CI, Forgejo, Gitea, Jenkins et les autres). Dans un dossier que vous n'avez pas approuvé, il lit et modifie les fichiers mais ne lance rien ; si vous ouvrez un autre dossier pendant qu'il travaille, il ne lance plus rien non plus.

## Comparer

*IA : comparer des modèles* envoie une même demande à quatre modèles au plus et montre côte à côte leurs réponses, leur vitesse et leur coût.
