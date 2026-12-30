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

- `Ctrl+L` opens the assistant. The selection, or the file and the caret's line, goes with the question. The functions and types your lines use elsewhere in the project go too. *Sent to the AI with your question*, under the answer, tells all that went.
- `@` names a file, `@selection`, `@problems`, `@diff`, `@terminal`, or what the project tools know: `@hotspots`, `@experts`, `@tests`, `@history`…
- The rules of the project (`AGENTS.md`, `.vyron/rules.md`, `.cursorrules`…) go with every question.
- If an answer names a file the project does not have, or a line past its end (`src/shop.py:90`), VYRON says so under the answer. An invented function or fact is not seen: check.

## Change the code

- `Ctrl+Shift+I` (*Edit with the Assistant*): say what to change; the change shows line by line, `Ctrl+Enter` accepts, `Esc` rejects. The AI also receives the functions and types your lines use elsewhere in the project, the problems reported in them and the team's notes about the file. *Excerpts sent to the AI* lists it all.
- The ✦ before a problem in *Problems* fixes it with AI.
- A right click: explain, document, write tests, make faster or simpler, translate to another language.
- *AI Review* reads your changes over, and the ✦ of the Git panel writes the commit message. When there are too many for one request, the files you write go before those of a tool (`Cargo.lock`). *Files sent whole to the AI* says, file by file, what went and what the AI did not read. Of a private file, only the name goes.
- In the tools (Decoder, Security Scanner, studios, terminal, translation…), *See the text sent to the AI*, under the answer, shows what left, with the secrets it recognizes replaced by dots.
- *Toggle AI Suggestions* proposes what follows, in grey; `Tab` takes it. The AI gets the text around the caret, and the functions of the project those lines use. Hover the *Tab* mark after the suggestion to see what was sent.

## Let the agent work

The *Agent* toggle by the question gives it a task. It reads, searches and edits the project, runs a command only once you allow it, proves a fix with the tests before and after, and lists every file it changed: keep them or undo them. With *Review first*, it writes nothing until you accept each piece.

Before it starts, *Mission* under the question tells how far it goes: the objective, the level, the folders, what it may use and its limits. You set these limits right there: steps, time, tokens, files changed, commands and tests. At one of them, it stops and asks you: *Go on* gives it as much again, *End here* keeps what is done. The time you take to answer does not count.

The level says what the agent may do, and VYRON stops it when it tries more. At level 1, it advises: it changes no file and runs nothing. At level 2, it proposes, and you accept each change. At level 3, it acts, and still asks you before a command, a private file or a file that runs code. At level 4, on Linux and macOS, it works alone in a copy: its commands start without a question, behind [a wall](../../security/sandboxing.md) that keeps them there. The Internet is still asked of you, and you review everything at the end.

At the end, VYRON says what is proved, from what it saw by itself and not from the words of the agent. *Done · proved by the tests* appears only when tests passed after the last change. Otherwise it says *not proved*, and why: no test, tests that are too old, or stopped before their end. The card also says whether a secret was added, which files to read first, what nobody checked, and the files that usually change with these and were left as they are.

The role says who you give the mission to. *General* does what you ask. *Review* reads what you changed and says what may break, without changing or running anything: VYRON checks that it read all of it and that the places it names are there. *Security* answers each alert of Security Scanner, without changing anything either; VYRON names those left without an answer. *Architecture* says how to make a change, file by file.

*Development* changes the code and writes the tests that go with it: without a new test that passed, the work is shown as *not proved*. *Debugging* looks for why something fails and fixes it: VYRON remembers the tests it saw failing, then passing once the code had changed. *Tests* writes tests and nothing else, in a copy; another file it changes is not taken, and VYRON counts the new tests it sees passing.

*Performance* makes something faster: VYRON measures the same command five times before and five times after, and says *faster* only when the difference is clear. *Documentation* writes documents and nothing else; VYRON checks that the files it names and its links exist. *Release* prepares the next version, its number and what is new, and never publishes it. These last two run nothing, and you review before anything is written.

A mission can go from one agent to the next. *→ +*, beside the role, adds the one that goes on; *Advised team* chooses from your request: *Debugging* and *Review* for a bug, for one. Each starts from what those before gave back and keeps to its own work. The one that reviews can send the work back once; if it still asks for a correction at the end, VYRON says so. All of it happens in a copy, within one budget, and nothing is written in your project before you agree.

*In the project* or *In a copy*, at level 3: in a copy, the agent changes the files and runs the tests on the side, and your project changes only with what you accept at the end. The copy has no private files, and nothing that Git ignores: if the tests need packages, the agent asks you to install them there. What is not taken is named. VYRON keeps this choice.

*Give it to another agent, at the same time*, beside the stop button, gives what you have just typed to a second agent. The “+” button lets the agent go on beside too. A list at the top of the assistant then says who works, who waits and what is ready to review. Two agents never change the same file at the same time: the second one waits until you accept or refuse the changes of the first, then starts from there.

*Try another solution*, under proposed changes, gives the same request to the agent or the model chosen, without showing it the first answer. VYRON then shows both side by side: files, lines, time, cost. *Run the tests on both* tries each in its own copy of the project and names the tests that one breaks. You keep one; the other is refused. What Git ignores, such as installed dependencies, is missing from these copies. The button does not appear when VYRON's agent has already written in the project.

On Linux and macOS, a wall of the system keeps the commands in the copy: they read neither your other files nor your keys, and have the Internet only if the question says so and you agree. Elsewhere, a command you allow can act outside the copy; the card of the mission says which. With the [container of the project](dev-container.md), the commands run in a container made for the copy.

*Where it may change files* keeps the mission to some folders of the project: elsewhere, the agent reads and changes nothing. VYRON keeps this choice for each project. A command you allow can still change other files.

Time and tokens are checked between two steps, so a long command can go a little over. When the provider does not say how many tokens it counted, VYRON estimates them. A file changed by a command is not in the count of files. Stopping the mission also stops the command running and what it started. An external agent has its own limits.

The conversation of each project comes back at the next launch. If VYRON closed, even abruptly, during a mission, it shows it to you with what was done: *Resume* goes on from there, *Give up* ends it. The agent then reads the files again; a change it had only proposed, not accepted yet, is lost.

A conversation stays on your computer, 90 days at most without being opened again. VYRON hides the secrets it recognizes in it, and does not put there the text of the files, nor an answer that follows the reading of a private file. *New conversation* erases the previous one from the disk. Not to keep them: *Settings › Keep conversations*. With two windows on the same project, only the first one keeps its own.

The agent is given the same way, with its task, what the selection uses, and the same list is under its work. For an external agent, it tells what VYRON gave it; what it reads in the copy afterwards is not there.

It also asks before it touches a file whose content will run: a script, a build file, and those of continuous integration (GitHub Actions, GitLab CI, Forgejo, Gitea, Jenkins and the others). In a folder you did not trust, it reads and changes files but runs nothing; if you open another folder while it works, it runs nothing more either.

Before changing or deleting a file, VYRON keeps a copy of it on your computer, for 30 days at most and within 1 GB. *Files the Agent Touched: Find Them Again* (*File* menu or palette) shows them, even after VYRON was closed: put a file back, look at it or save it elsewhere, and delete the copies whenever you want. They do not leave your computer, but they are not encrypted, not even those of private files.

*AI Journal* (*File* or *Understand* menu, or palette) keeps what the agents did, task by task: your request, the files sent, each command, each question with your answer, and what you accepted or refused. It stays on your computer, with no time limit, even if you do not keep conversations, and only you can erase it. A line changed afterwards shows: the window gives its number. What files hold and the answers of the AI are not in it; the secrets recognised are hidden.

Before a command, VYRON copies in the same way the project files Git could not give back, and names those it does not copy: dependencies, build folders, files that are too large. When it cannot keep a copy, it asks you before going on. Not covered:

- a command that deletes `.git`, rewrites branches or acts outside the project;
- a file made while a command runs;
- what an external agent writes by itself in the project: it works in a copy, but it has the same rights as you.

So read each command before you allow it.

The commands and the tests the agent runs do not receive the passwords, keys and tokens held in your environment variables (`PASSWORD`, `API_KEY`, `GITHUB_TOKEN`…), and their values, from 8 characters on, are hidden in what the model reads. A test that needs a key therefore fails for the agent: run it yourself in *Test Radar*.

A command of the agent waits for its turn, five minutes at most: when *Test Radar*, *Performance Observatory* or *Build Flow* is already working in the project, the panel says what it waits for, then it starts. What you run yourself always starts at once. VYRON does not see what runs in a terminal, in an external agent or in another VYRON.

VYRON knows these variables by their names: a password under another name, or in an address such as `DATABASE_URL`, is passed to the command. This prevents a leak by accident, not a hostile program: what runs has the same rights as you.

## Give the agent tools (MCP)

A tool server is a program installed on your computer that gives the agent what VYRON does not have: your tickets, your database, your browser… It speaks the MCP protocol, and its instructions say how to start it.

1. In *Preferences*, *Assistant*, *Tool servers (MCP)*, choose *Add a server…*: a name, its program, its arguments, one per line. If its instructions give a block of JSON, paste it in place of the program: it fills the rest.
2. If it needs a key, put the key in a variable of your computer and write the name of that variable in *Advanced*, never its value.
3. *Check* starts it for a moment in an empty folder and shows its tools, without using any.

**An online service** sometimes gives an address instead of a program: paste it in the same place (`https://…`), with the name of the variable that holds its key. VYRON sends this key to this address only. What the agent gives its tools leaves for that service, once you agree. A service where you have to sign in with the browser is not supported yet.

The server starts with a mission that may act, in a trusted folder, and stops with it. Before each tool, the agent asks for your agreement and shows what it gives it; *Always* is for that tool, during the mission. VYRON does not know what a tool does: it has your rights, may act out of the project, and nothing can then be undone. A project cannot add a server. The external agents only get those you tick for them.

## Work with an external agent

An external agent is a program of your computer that can work with an editor (ACP protocol). VYRON chooses none for you. *See the public list…*, at the same place, [installs one after your yes](../../ai/external-agents.md#la-liste-publique).

1. In *Preferences*, *Assistant*, *External agents*, choose *Add an agent…*. Give it a name, then type the name of its program: VYRON looks for it and shows where it found it. When it finds OpenCode or Gemini CLI, [both tried](../../ai/external-agents.md), it offers to fill in the form. Its documentation says which arguments the ACP protocol needs; write one per line. A project can neither add one nor change one.
2. Click *Check*. VYRON starts the agent for a moment in an empty folder, without your project, and says what is wrong: program not found, argument forgotten, sign-in needed. If the agent needs you to sign in, choose how.
3. Choose the mode in which it asks before acting, from its own descriptions, then *Save*.
4. In the assistant, turn on *Agent*, then choose it above your question.
5. The first time you start it, read what VYRON tells you before you accept.

A check that goes well does not say that your account or your key is right: you will see it at your first request. VYRON keeps no key of an agent. If yours reads a key from a variable, add the name of that variable under *Advanced*. If the agent refuses your account later, *Check* also lets you sign in again. If VYRON, opened from the Dock or the menu, does not see the variable, open it from your terminal.

It works in a copy of the project. The copy protects your project, where VYRON writes only what you accept, but not the rest of your computer, where the agent can read, change or delete files and use the Internet, like any program you start.

The agent asks for your permission as its own settings say: if VYRON does not know in which mode it asks, it offers you the modes of the agent. To change a file of the copy, it does not have to ask you: at the end, you review each change and choose what VYRON writes. If the agent stops in the middle, what it had done is still offered to you.

VYRON also lends it what it understands of the project: its health, its last tests, the notes of the team, the history, who knows which file, what uses a function. The agent asks for it when it needs it; it can only read, and the secrets are hidden. Like your files, what it asks for goes to the service it uses, and the list of what it is given does not show it. To lend nothing, untick *Lend it what VYRON understands of the project* in its settings.

If the agent writes in the original folder all the same, VYRON does not prevent it, but tells you at the end which files changed without review. It does not tell you about those Git ignores or your settings exclude.

What you accept is written or deleted in your project once a copy of what it replaces is kept, and you can undo it. Later, even after VYRON was closed, *Files the Agent Touched: Find Them Again* gives it back. If no copy can be kept, nothing is written before you say so. A file you made read-only stays as it is: neither the agent nor what you accept from it replaces it.

## Compare

*AI: Compare Models* sends one request to up to four models and shows their answers, speed and cost side by side.
