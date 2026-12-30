# Understand a project

**English** · [Français](../fr/understand-a-project.md) · [Español](../es/understand-a-project.md) · [All guides](../../../README.md#guides)

These tools read the project on your computer. The welcome screen of an open project starts with its health and opens the search by meaning, *Hotspots*, *Knowledge Map*, *Project Memory* and the agent in one click. The *Understand* menu gathers all these views; those marked *Tools* are in the menu next to it, and the palette knows them all.

## Where to start

*Understand › Project Health* sums it all up, in the order to deal with it: secrets left in the code, dependencies with a known flaw, failing tests, files nobody still around knows… Each step names its files, opens its tool, and a grade from A to E sums it up.

VYRON keeps the score of each day the project is open, on your computer. From the second day, a curve shows it over 90 days; put the mouse over a day to see what cost it points. A folder you did not trust is read without Git: its score is partial, and is not kept.

The window also tells which hot spots are getting worse, compared with a month before (or with the first day known, when it is at least a week old). A file is there when two of these three signs are met: it changes more often, it grew, or people who wrote in it are no longer around. A message says it once, the day VYRON finds it. Getting worse takes no points by itself.

Before you commit, the Git view says the same of your change alone, and what the score would become: see [Understand a change](git.md#understand-a-change).

## Ask where something is

*Understand › Search by Meaning*, or the bar under the health of the project: ask a question in your own words, such as “Where is the price of an order computed?”. VYRON shows the excerpts of code nearest in meaning, even when they use none of those words, and one click opens the file at the right line.

This search needs an embedding model, which you choose the first time. With [Ollama](https://ollama.com) on your computer, `ollama pull embeddinggemma` downloads it and your code never leaves it. With another provider, the window says to which address the excerpts go. Either way, private files (`.env`, keys) are left out and the secrets recognized are masked. The first question makes the model read the whole project; the next ones, only what changed.

The whole project is read, up to 100,000 excerpts (about three million lines). The first reading of a large project takes a while: you can stop it, what was read is kept, and the next question goes on from there. To go faster, name a folder in the *In the folder* field.

The agent uses the same model when it searches the project; it does not make it read more than 4,000 new excerpts for a question, and knows what is not read yet. To stop it, for the agent as for you: *Change model*, then *Stop using a model*.

## The code and its history

| Tool | Key | What it shows |
| --- | --- | --- |
| Code Timeline | `Ctrl+Alt+T` | every version of a file, from Git and your saves |
| Hotspots | | the files both big and often changed |
| Knowledge Map | `Ctrl+Alt+H` | who knows which code, and the bus factor |
| Project Graph | `Ctrl+Alt+P` | the files and their imports, with the cycles; the architecture, and what would make it simpler; the card of a file or a function: its code, its history, its tests, its links, its security problems, the agents at work there, its slow points, what builds it |
| What May Break? | `Alt+Shift+F12` | before you change the function at the caret: the code that depends on it and the tests that go through it |
| Code Radar | `Ctrl+Alt+R` | the `TODO`s and `FIXME`s with their age, and forgotten secrets |
| Repo Weight | | what makes the repository heavy, and what to do |

In *Project Graph*, pick a file then one of its functions, or look for it by its name. Its card shows its code and the commits that changed it. It also says what uses it, which tests try it, even through other functions, and what it uses. It is read in your code, without AI and without running anything. A “?” marks a link that is not certain: it may be another function of the same name. “No test found” means that VYRON sees none.

Before you change a function, put the caret in it and press `Alt+Shift+F12`: its card says how many tests go through it, the code that depends on it, and the tests that were already failing. If there is none, write one first.

In the drawing, a shield marks a file where *Security Scanner* finds a problem, and a rocket a file where an agent works or waits for you. The card gives the exact line, and leads to the conversation of the agent.

The *Architecture* tab looks at the parts of the project: its crates in Rust, its folders elsewhere. It says how many are linked, which ones use each other in a circle, and what share of the files a change may touch. Below, VYRON suggests files to move or links to cut. Tick some: the numbers of the next column say what it would give. Nothing is changed; a click on a link opens the file to rework.

A project may also give itself rules: which part never uses another, or uses only some. *Write rules*, in the same place, makes `.vyron/architecture.toml`, which goes with the code:

```toml
format = 1

[[rule]]
from = ["src/ui"]
never = ["src/database"]
why = "The window asks the services."

[[rule]]
from = ["src/core"]
only = ["src/text"]
```

A place is a folder or a file, from the root of the project; `*` stands for anything inside a name (`crates/*/src`). `only` always lets a part use itself. The tests may use everything. The tab shows each link that breaks a rule, with why there is one, and a click leads to the line. It also warns when a rule names a folder that is not there: renamed, or misspelt, it protects nothing. The AI is given these rules before it writes, and the step `check = "architecture"` of a [workflow](../../platform/workflow-engine.md) stops when one is broken.

Further down, two lists:
- *Files that do several things at once*: in each one, groups of functions never use each other. Each group has at least 100 lines and could have a file of its own.
- *Data that go from one part to another*: for each type, the part that defines it, those that give it and those that use it. A click shows where. Write the name of a type or of a part to find it.

*Compare with…* puts beside it the last commit, a version or another branch, and lists the links that came and went since.

A flame marks a file with a function that costs a lot, once measured in *Performance Observatory*, tab *By function*. The card also says which workflow, or which job of your CI, tests or builds what you look at, and which file comes out of it: a click leads to the step, or to the installer that was kept.

You can also ask the AI about what you look at: the project, a file or a function. Under the answer, VYRON lists the elements it cites: a click leads there. If it cites none, or makes one up, you are told.

Rename or move the folder of a project: VYRON finds its health curve, its past test runs, the last check of its dependencies and the index of the search by meaning. A copy of the project starts with nothing: the two never mix. If you delete a project and clone it again, VYRON asks whether it is the same one. The moved folder asks for your trust again.

## Dependencies and builds

- *Dependency Guardian* (`Ctrl+Alt+G`): each dependency, its latest version and its known flaws, those of what it brings included. *Licences* sorts all the components by what their licence asks, with who brings each one; they are read on your computer, nothing is sent. *Export the SBOM* writes all of it in a CycloneDX file.
- *Visual Pipeline* (*Tools*): the CI of the project drawn as a graph, with its last twenty runs on GitHub, GitLab, Gitea or Forgejo, their logs and their errors. *Run again* takes a connected account, then your agreement.
- *Changelog Writer* (*Tools*, `Ctrl+Alt+Y`): the commits since the last tag, sorted into a changelog; *Prepare the release…* puts the number in the files, commits and tags ([how](git.md#prepare-a-release)).

## Share what you know

- *Project Memory* (`Ctrl+Alt+M`): notes and decisions, for the project or pinned to a line (`Ctrl+Alt+K`), kept in `.vyron/memory.json`. The assistant reads them. Your team replies there, and *Settle* takes a note out of the list without losing it. What the others wrote since you last read is marked *New*. When two branches each wrote notes, VYRON keeps them all at the merge, and solves the conflict of this file itself. *History* says what became of each, read in the commits: who wrote it, what it said before, who settled it or took it out.
- *Code Tours* (`Ctrl+Alt+O`): a walk through the code, step by step, kept in `.tours/`.
- *Work Journal* (*Tools*, `Ctrl+Alt+A`): your days, kept on your computer; the stand-up is written for you.
