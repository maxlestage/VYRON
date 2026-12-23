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

## Work with an external agent

An external agent is a program already installed on your computer that can work with an editor (ACP protocol). VYRON installs none and chooses none for you.

1. In *Preferences*, *Assistant*, *External agents*, choose *Add an agent…*. Give it a name, then type the name of its program: VYRON looks for it and shows where it found it. Its documentation says which arguments the ACP protocol needs; write one per line. A project can neither add one nor change one.
2. Click *Check*. VYRON starts the agent for a moment in an empty folder, without your project, and says what is wrong: program not found, argument forgotten, sign-in needed. If the agent needs you to sign in, choose how.
3. Choose the mode in which it asks before acting, from its own descriptions, then *Save*.
4. In the assistant, turn on *Agent*, then choose it above your question.
5. The first time you start it, read what VYRON tells you before you accept.

A check that goes well does not say that your account or your key is right: you will see it at your first request. VYRON keeps no key of an agent. If yours reads a key from a variable, add the name of that variable under *Advanced*. If the agent refuses your account later, *Check* also lets you sign in again. If VYRON, opened from the Dock or the menu, does not see the variable, open it from your terminal.

It works in a copy of the project. The copy protects your project, where VYRON writes only what you accept, but not the rest of your computer, where the agent can read, change or delete files and use the Internet, like any program you start.

The agent asks for your permission as its own settings say: if VYRON does not know in which mode it asks, it offers you the modes of the agent. To change a file of the copy, it does not have to ask you: at the end, you review each change and choose what VYRON writes. If the agent stops in the middle, what it had done is still offered to you.

If the agent writes in the original folder all the same, VYRON does not prevent it, but tells you at the end which files changed without review. It does not tell you about those Git ignores or your settings exclude.

A text you let the agent delete can be found again: create an empty file with the same name in the same place, then open *Code Timeline*, which keeps its last version.

## Compare

*AI: Compare Models* sends one request to up to four models and shows their answers, speed and cost side by side.
