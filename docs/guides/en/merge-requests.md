# Merge requests

**English** · [Français](../fr/merge-requests.md) · [Español](../es/merge-requests.md) · [All guides](../../../README.md#guides)

A merge request (*pull request* on GitHub) proposes a branch to the project, and people talk about it before it goes in. *Tools › Merge Requests* does it in VYRON, for a project on GitHub, GitLab, Gitea or Forgejo, on the public sites or on a server of your own.

## Read one

The list shows those that wait, the last moved first. Open one: its discussion, then its files. A file shows each line taken away and added, with what was said at this line. A comment about a line that changed since is at the end of its file, marked *on an older version*.

A public project is read without an account. A private one, and every answer, take [your account](git.md) of the site.

## Answer

- **A line**: press it, and write. Your text goes on the site at once, under your name.
- **A discussion**: *Reply* under it.
- **The whole**: *Give your opinion*, then *Approve*, *Ask for changes* or *Only comment*. GitLab has no way to ask for changes from outside: only the two others are there. On your own request, you can only comment.

What you say is for the commit you read. If someone added others since, the site refuses, nothing is done in your name, and your text stays in the window.

## Merge

*Merge…* asks first, and names the branch it goes to. *In a single commit* joins the commits into one. The rules of the project stay those of the site: VYRON does not go around an approval or a check that is missing.

## Propose yours

1. Work on [a branch](git.md) of your own, commit, and publish it.
2. In the list, *Propose* shows the name of your branch. Give a title, say what it changes and why.
3. Tick *Draft* while it is not finished.

## What your token may do

The one VYRON has you make for your projects lists them and publishes. Requests take one more right, only if you use them; add it on the page of your token:

| Site | To read | To answer, propose and merge |
|---|---|---|
| GitHub | Pull requests: Read-only | Pull requests, and Contents to merge: Read and write |
| GitLab | `read_api` | `api` |
| Gitea, Forgejo | `read:repository`, `read:issue` | `write:repository`, `write:issue` |

## Not there yet

Bitbucket and Azure DevOps, choosing who reviews, and settling a discussion: their page on the site does it.
