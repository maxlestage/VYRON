# Work as a team

**English** · [Français](../fr/team.md) · [Español](../es/team.md) · [All guides](../../../README.md#guides)

Several people on a project already share its code, its notes and its rules through [Git](git.md), and talk about it in [merge requests](merge-requests.md). A server of your own adds what Git does not carry: who is there now, and the notes as they are written.

VYRON does not need it. Nobody but your team runs it, and nothing goes to it before you say so.

## Someone runs the server

`vyron-server` is a program of its own, for a computer that stays on.

```sh
vyron-server init our-server "The shop"
vyron-server serve our-server
```

`init` prints the first invitation. The server answers its own computer only, until it has a certificate: [how to open it to a team](../../platform/server.md) (in French).

## Join

*Tools › Team*, then the address of the server, the invitation, your name and that of this computer. There is no password: your computer keeps a key in the keychain of the system.

Then make a team, and invite the others. An invitation is good once, for a week: send it by a way you trust.

| | Reads | Writes | Decides who is there |
|---|---|---|---|
| Guest | yes | no | no |
| Member | yes | yes | no |
| Owner | yes | yes | yes |

## Share a project

Open it, then *Share it with…* in the same window. For the others, *Open with…* offers it by itself when their project has the same Git address.

- **Who is there** shows in the status bar.
- **The file you look at** is told only if you tick it, and never one that keeps secrets.
- **The notes** of *Project Memory* are put together as they are written. When two people change the same one, both texts stay. They stay in Git too, for whoever does not use the server.

*Stop sharing here* ends it for you alone.

## The files the project made

Once the project is shared, the *Team* window shows the files [your workflows](../../platform/workflow-engine.md) kept. *Send to the team* puts them on the server, with their commit and their commands; *Take* puts them among your versions, checked. Nothing goes nor comes by itself.

## Tasks

A note of *Project Memory* can be something to do: tick *To do* and say by whom. The filter *To do* gathers them, *It is done* settles them, and the first page of the console shows yours.

## A computer that works for the team

An owner adds a worker in the *Team* window: a computer that runs your workflows in your place. *Run there* gives it the project at the commit you are at, if it is pushed already; its steps, what they write and what they make are read in the same window. It takes only the projects its owner named, and never a deployment: [setting it up](../../platform/server.md#les-exécuteurs).

## Without a connection

Everything goes on. VYRON tries again by itself: what you wrote leaves then, and what you missed comes once.

## From a phone

*Open the console*, at the bottom of the *Team* window, gives an address and a code. In any browser you see the projects, who is there, and the notes; you answer them, and an owner invites or takes someone out. The code is good once, for five minutes. *Add to Home Screen*, in the menu of the browser, makes it an application of the phone, without a store.

Tick *My console shows what goes on here, and I answer it*: the page *Your work* then shows your agents and your workflows, to you alone. You read what they ask and what they change; you refuse, stop, or allow a command once. What could be lost is decided on the computer. Whoever runs the server could answer in your place, within these limits: [the details](../../platform/server.md#votre-travail-de-loin).

## A computer lost, someone who leaves

*Your computers on this server* takes one out: it is cut at once. An owner takes someone out of the team in the same way. What they wrote stays.

## Not there yet

Several carets in the same file. For that, share a branch.
