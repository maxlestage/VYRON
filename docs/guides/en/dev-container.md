# Work in the container of the project

**English** · [Français](../fr/dev-container.md) · [Español](../es/dev-container.md) · [All guides](../../../README.md#guides)

Many projects describe their environment in a file, `.devcontainer/devcontainer.json`: which tools, in which versions. VYRON starts that environment with Docker or Podman. There is nothing else to install, and your files stay on your computer.

**This is a beginning.** Terminals, tasks, tests, Build Center, workflows, the commands of the agent of VYRON, language servers and the debugger run in it, and what you measure is measured there. External agents still use the tools of your computer. It has been tried with a real Docker on Linux; not yet on Windows nor macOS.

## Start it

1. You need Docker, started, or Podman. When both are there, VYRON takes Docker.
2. Open the project. If it describes a container, *Container* appears in the status bar: click it, or go through *Tools › Development container*.
3. Read what it asks, then *Start*. The first time, the image is downloaded or built: it can take several minutes, and you can go on working.

Nothing starts without that click, nor in a folder you have not trusted.

## Read what it asks

The window first shows what touches your computer:

- a command run on your side, outside the container;
- a folder of your computer that the container could read, and change if nothing prevents it;
- one of your variables, of which only the name is shown;
- an open port, and a right that containers do not usually have.

A triangle marks what deserves a real reading. If the image asks for more than the description, it does not get it, and the window says so.

The tools the description adds (*features*) are named too. VYRON downloads them when you start, from the address written there, and installs them in the image. If one of them asks more of your computer than the description says, nothing is done: the list grows, and you have to click again. A project that keeps a `devcontainer-lock.json` gets exactly the versions written in it.

## With several containers

Some projects describe several containers with Compose: the site in one, its database in another. You work in the one the description names; the others start, stop and go with it.

The window names them, and shows what each asks of your computer, once all the Compose files are read. If that changes between your reading and your click, nothing starts: the list is brought up to date, and you have to click again. It takes “docker compose”, which comes with Docker Desktop.

## With Podman

There is nothing to set up: what you write in the container is yours here too, even without administrator rights. Three differences:

- A `Dockerfile` that starts from a short name (`FROM node:24`) may be refused: Podman does not always know where to look. Write `docker.io/library/node:24`.
- For several containers, you also need “docker compose” (not `podman-compose`), and the service of Podman: `systemctl --user enable --now podman.socket`.
- On Fedora and its relatives, the SELinux protection is lifted for this container, or it would not read the project.

## Work in it

- *New terminal* and the tasks open in the container. Its name is on the tab, and in green in the status bar.
- For a terminal of your computer, choose its shell in the menu beside *+*.
- A file named by a program of the container opens with a click, at its place here.
- What you create in the container is yours here too.
- Test Radar, Build Center and workflows follow too, once the container is joined. Their errors still lead to your files.
- Performance Observatory and Build Flow measure what happens in the container; the word *Container* says so. These figures are never compared with those of your computer. Only the *By function* tab still measures here.
- If a language server is installed in the container, it is the one that completes and underlines: it knows the libraries of there. *Go to definition* opens their source, read-only. Otherwise VYRON keeps the one of your computer, and the status bar says so.
- The debugger (F5) runs your program in the container, and stops on your files. If it is not installed there, the console gives the command: add it to the image so as not to do it again. *Attach to a Running Program* also shows the programs of the container, marked *Container*; when you stop, the program goes on. If the system refuses, add `"capAdd": ["SYS_PTRACE"]` to the description and remake the container: VYRON never gives that right by itself.
- When the agent of VYRON works in a copy of the project, a container like it is made for that copy, with what you had installed, and removed at the end. Of your files it sees only this copy; the volumes of the project are not there. But it has the same network: a command you allow can change the database of another container.
- A step done on your computer is done again in the container: its tools are other tools.
- A step that asks for shelter (`writes` or `internet`) does not run there: VYRON puts up none inside a container, and says so.
- The commands VYRON prepares are those of the container: the Python of its `.venv`, its programs, its shell. A `.venv` made on your computer does not work there: VYRON leaves it aside, make it again there.

## Stop, make again, delete

- *Stop* keeps what was installed in the container. When you close VYRON it stops too, unless the project asks otherwise.
- *Make again* follows a description that changed. What you had installed in it by hand is lost.
- *Delete* removes the container and the image made for it. Volumes that have a name stay, with the data of a database for example. None of the three touches the files of the project.

## What is not followed yet

- An added tool that is on a private registry: VYRON does not sign in to one.
- A project that is on another computer.
