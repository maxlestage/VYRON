# Work on another computer

**English** · [Français](../fr/another-computer.md) · [Español](../es/another-computer.md) · [All guides](../../../README.md#guides)

*File › Open a Folder on Another Computer (SSH)…* opens a folder of a server. The interface stays on your computer, and nothing is installed there.

**This is a trial.** You can read, edit, save, rename and delete. Once you say yes, searches, terminals and Git work there. Tasks and language servers are not possible there yet. It was tried with a real server on Linux; not from Windows or macOS yet.

## Open

1. Type the address, such as `nora@example.com:/srv/shop`, or choose a computer of your SSH settings.
2. The first time, VYRON shows the fingerprint of the computer. Compare it with the one given by the person who runs it.
3. If a password is asked for, it stays in memory until VYRON closes. It is never written.

VYRON uses the `ssh` program of your system, with your keys and your settings.

## Edit

- A file comes when you open it. The greyed names are on the other computer only.
- What you save is written here first, then sent. The status bar says when it is there.
- If the connection drops, go on: everything leaves once it is back, even if you closed VYRON in the meantime.
- If somebody changed the file there, nothing is written over: compare, keep yours or take the other one.

## Rename and delete

- Renaming, moving and deleting are done there first: you have to be connected.
- The other computer has no trash, so *Delete…* asks you first. What had already come here goes to the trash of this computer.
- A file that changed there since it came here is neither renamed nor deleted: open it first.
- What is added, changed or deleted there shows by itself after a few seconds.

## Search

*Search in the project* looks in the files that are already here. *Search on … too*, or Enter, looks in all the others and brings those that hold the text.

The first time, VYRON asks whether it may run programs there: they are `find` and `grep`, that change nothing. Your yes is for this folder only, terminals and Git included. To take it back, click on the computer in the status bar.

## Open a terminal

*New Terminal* opens on the other computer, in the folder of the project, with the shell of your account. *Open a Terminal Here*, in the explorer, starts from the folder you chose. What you type in it runs there.

- A password you already gave is not asked for again. If another one is needed, the question comes in a window, never in the terminal.
- If the connection drops, the terminal says so and what ran in it stops. Enter opens another one.
- For a terminal of this computer, choose its shell in the menu beside *+*. It opens in your home folder.

## Use Git

The Git view, the differences and the history show the repository of the other computer. Staging, committing, switching branches, putting changes aside, pulling and pushing are done there too, with the Git installed there and the settings of your account.

- Save, then commit: VYRON waits until your files have arrived before it runs Git.
- After you switch branches, the open files update by themselves. A text you did not save is kept.
- If Git needs a password to push, do it in a terminal of the other computer.
- The repository has to begin in the folder you opened. Rearranging commits is still done in a terminal.

## The copy here

The files you opened are kept on this computer, in a folder that only your account can read. To erase them, open the same window and choose *Forget…* beside the folder: nothing changes there.

A copy that is not opened for 30 days goes by itself, unless something in it waits to be sent.
