# Work with AI

**English** · [Français](../fr/ai.md) · [Español](../es/ai.md) · [All guides](../../../README.md#guides)

Nothing is sent until you ask, and you choose where it goes.

## Choose a model

The AI item of the status bar (or the welcome screen) picks the provider:

- **free and without a key** to start with (Pollinations);
- **on your computer**: Ollama or LM Studio, nothing leaves it; Ollama models are downloaded from the same menu;
- **some twenty providers** (OpenRouter, Groq, Gemini, Mistral, Anthropic, OpenAI, DeepSeek…) or any OpenAI-compatible server.

A key pasted in the settings is kept in the keychain of the system, never in the settings file. *Save and test* checks it. It never travels in clear (`http://`) to another computer: only over `https`, or to a model on your machine.

## Your secrets

The passwords, keys and tokens VYRON recognises are hidden in everything VYRON sends to a model, and put back in an edit, a translation or a code suggestion. A secret VYRON does not recognise would go as it is: check what you send. A private file (`.env`, a key) goes to an online provider only once you agree, and nothing is suggested in it.

## Ask

- `Ctrl+L` opens the assistant. The selection, or the file and the caret's line, goes with the question.
- `@` names a file, `@selection`, `@problems`, `@diff`, `@terminal`, or what the project tools know: `@hotspots`, `@experts`, `@tests`, `@history`…
- The rules of the project (`AGENTS.md`, `.vyron/rules.md`, `.cursorrules`…) go with every question.

## Change the code

- `Ctrl+Shift+I` (*Edit with the Assistant*): say what to change; the change shows line by line, `Ctrl+Enter` accepts, `Esc` rejects.
- The ✦ before a problem in *Problems* fixes it with AI.
- A right click: explain, document, write tests, make faster or simpler, translate to another language.
- *Toggle AI Suggestions* proposes what follows, in grey; `Tab` takes it.

## Let the agent work

The *Agent* toggle by the question gives it a task. It reads, searches and edits the project, runs a command only once you allow it, proves a fix with the tests before and after, and lists every file it changed: keep them or undo them. With *Review first*, it writes nothing until you accept each piece.

It also asks before it touches a file whose content will run: a script, a build file, and those of continuous integration (GitHub Actions, GitLab CI, Forgejo, Gitea, Jenkins and the others). In a folder you did not trust, it reads and changes files but runs nothing; if you open another folder while it works, it runs nothing more either.

## Compare

*AI: Compare Models* sends one request to up to four models and shows their answers, speed and cost side by side.
