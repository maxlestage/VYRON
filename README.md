# VYRON — The IDE that understands your code.

**English** · [Français](README.fr.md) · [Español](README.es.md)

![The VYRON logo](assets/icons/vyron-128.png)

**VYRON** is a code editor written in Rust, for Linux, Windows and macOS. It helps you write, run and understand code, depends on no other editor, and keeps your work on your computer.

**Site:** https://maxlestage.github.io/VYRON/ · **Try it:** [install a test build](docs/guides/en/install.md)

VYRON already works, but no official release is out yet: every change makes a test build. The [roadmap](docs/feuille-de-route-4.0.md) (in French) has ten phases; the first one, phase 0, is in progress: finishing what is started and fixing the known defects.

## What it does

- **Tools that read your project**: its health right on the welcome screen and day after day, hot spots, who knows what, dependencies, databases, security. [Understand a project](docs/guides/en/understand-a-project.md)
- **An editor of its own**, fast on big files: several carets, folding, a split view, 77 languages coloured, 35 themes. [Edit code](docs/guides/en/edit.md)
- **Language servers** for some sixty languages, installed when you ask, **and a debugger** for Rust, C, C++, Python, Go, Rythme, JavaScript and TypeScript. [Languages](docs/guides/en/languages.md), [run and debug](docs/guides/en/run-and-debug.md)
- **Git in the editor**: changes in the margin, staging a single change, history, rebase, conflicts. [Git](docs/guides/en/git.md)
- **Online projects**: a project is chosen in the list of yours (GitHub, GitLab, Gitea, Forgejo, Bitbucket, Azure DevOps) or opens from its address, and is published without cloning it, even when others have changed it in the meantime. The projects kept on your computer are in a list: you update or remove them without losing your work. Signing in and publishing have not been tried yet with a real account, nor opening a project on the real sites of Forgejo, Bitbucket and Azure DevOps. [Git](docs/guides/en/git.md)
- **Merge requests** of GitHub, GitLab, Gitea and Forgejo: read file by file, commented at the line, approved, merged after you agreed. Tried on imitated sites, not yet with a real account. [Merge requests](docs/guides/en/merge-requests.md)
- **A team, with a server of your own** (`vyron-server`): who is on the project now, and its notes put together as they are written, the files it made, a console for the phone, and computers that run its workflows. VYRON works without it. Tried on one computer, not yet by a real team. [Work as a team](docs/guides/en/team.md)
- **AI of your choice**, free, local or paid, and an agent that proves its fixes with the tests. [AI](docs/guides/en/ai.md)
- **Help everywhere**: `F1` opens the guide inside VYRON, in French, English or Spanish.

## Guides

One short guide per task.

**Start**

- [Install VYRON](docs/guides/en/install.md)
- [First steps](docs/guides/en/first-steps.md)
- [Settings, themes and comfort](docs/guides/en/settings.md)

**Write**

- [Edit code](docs/guides/en/edit.md)
- [Find your way](docs/guides/en/find.md)
- [Write Markdown](docs/guides/en/markdown.md)
- [Edit with Neovim](docs/guides/en/neovim.md)

**Build and ship**

- [Languages and language servers](docs/guides/en/languages.md)
- [Run, test and debug](docs/guides/en/run-and-debug.md)
- [Tests](docs/guides/en/tests.md)
- [Deploy, and go back](docs/guides/en/deploy.md)
- [Work with Git](docs/guides/en/git.md)
- [Merge requests](docs/guides/en/merge-requests.md)
- [Work as a team](docs/guides/en/team.md)
- [Work on another computer](docs/guides/en/another-computer.md) (trial)
- [Work in the container of the project](docs/guides/en/dev-container.md) (beginning)
- [Work with AI](docs/guides/en/ai.md)

**Look deeper**

- [Understand a project](docs/guides/en/understand-a-project.md)
- [Everyday tools](docs/guides/en/everyday-tools.md)
- [Databases](docs/guides/en/databases.md)
- [Check security](docs/guides/en/security.md)
- [Extensions](docs/guides/en/extensions.md)
- [Your first extension](docs/guides/en/first-extension.md)
- [Write an extension](docs/guides/en/write-an-extension.md)
- [An extension in Go](docs/guides/en/extension-in-go.md)
- [Show a panel from an extension](docs/guides/en/extension-panels.md)
- [An extension as a step of a workflow](docs/guides/en/extension-checks.md)
- [An extension that talks to a service](docs/guides/en/extension-services.md)
- [An extension that brings themes](docs/guides/en/extension-themes.md)
- [Sign an extension](docs/guides/en/sign-an-extension.md)
- [Propose an extension](docs/guides/en/propose-an-extension.md)

**Help and take part**

- [Report a bug](docs/guides/en/report-a-bug.md)
- [Build VYRON and its site](docs/guides/en/contribute.md)

## In this repository

- `crates/`: VYRON, in Rust (edition 2024), with an interface drawn by egui.
- `site/`: its website, written in [Rythme](https://github.com/maxlestage/Rythme) with [Facile](https://github.com/maxlestage/Facile).
- `sdk/`: what an extension in Go is written with.
- `scripts/`: installers, releases and measures, in shell and in Python.
- `docs/`: these guides, the [roadmap](docs/feuille-de-route-4.0.md), the [target architecture](docs/architecture-cible.md) and [today's figures](docs/chiffres.md) (in French).

Every push is formatted, linted and tested, then built for every system; see [Build VYRON and its site](docs/guides/en/contribute.md).

© 2026 Maxime Nathan Lestage. All rights reserved: see [LICENSE](LICENSE).
