# Work with Git

**English** · [Français](../fr/git.md) · [Español](../es/git.md) · [All guides](../../../README.md#guides)

VYRON uses the `git` of your computer, with your credentials. A folder without a repository gets the offer to make one.

## See the changes

- In the margin, green for added lines, blue for changed ones, a red mark for removed ones. A click shows the old lines, puts them back, or **stages this change alone**.
- At the end of the caret's line: who changed it last, when, and why.
- In the explorer, a letter for each changed file (M, A, U, D).

## Commit

`Ctrl+Shift+G` opens the Git view: `+` stages, `−` unstages. Write the message, `Ctrl+Enter` commits. The ✦ button beside *Commit* writes the message with the AI, in the style of your recent commits.

## Understand a change

Above the changes, unfold *Understand this change* (or *Understand › Git: Understand This Change*). Before you commit, VYRON tells you there:

- what the score of *Project Health* would become, and what moves it;
- the secrets you were about to commit, with their line;
- the files to look at closely: those that change often, those nobody still around knows, those another person knows best, whom to ask for a review;
- the tests found for each code file;
- the files that nearly always change with these, and are missing here: a habit read in your last 100 commits, for you to judge.

If you staged changes, only those are read. *Since main* says the same of all the commits of your branch.

The tests are found by reading the code: those that import the file or bear its name. Once the lines are measured in Test Radar, those you add without a test are pointed out. The first reading goes through the whole history and takes a few seconds in a large repository; nothing is sent.

## Branches and sync

A click on the branch in the status bar lists the branches; type a new name to make one. Fetch, pull and push are at the head of the Git view.

- **Merge**: *Git: Merge a Branch Here…*, then choose it: its commits come in the branch you are on. Save your files first. If both changed the same lines, the Git view shows the files to settle, or aborts the merge. To talk about it with others first: [merge requests](merge-requests.md).
- **Delete**: *Git: Delete Branch…*. VYRON first says whether some commits are nowhere else, and which. Only the branch of this computer is deleted; the one on the site stays. The message gives its last commit: `git branch name commit` puts it back.
- **Clone**: *File › Clone a Git Project…*, its address or your list, a branch, then the folder to put it in. You have the whole history and all the branches, in a folder of your own. A token given to VYRON is not written there: to pull and push, Git signs in its own way.

## Prepare a release

*Tools › Changelog Writer* (`Ctrl+Alt+Y`) sorts the commits since the last tag and suggests the next number. *Prepare the release…* does the rest, in a whole project of this computer:

- **The files**: VYRON shows those that say the version (`Cargo.toml`, `package.json`, `pyproject.toml`…) and those that change with them, like `Cargo.lock`. Tick those that take the new number; a file of another number stays as it is.
- **Commit and tag**: the number, the notes in `CHANGELOG.md`, a commit of these files alone, then the tag. Your other changes stay apart. *Only change the files* stops before Git.
- **Send**: nothing leaves without your yes. VYRON says the branch, the tag and where they go; both leave together, or neither.
- **The page of the release**: once the tag is sent, *Page of the release on…* looks at what there is on GitHub, GitLab, Gitea or Forgejo. If there is no page yet, VYRON shows the title, the notes read in `CHANGELOG.md`, the project and your account, then makes it after your yes. *Publish v1.2.0…*, next to the tag chosen, leads there too for a release made before. If the tag is not on the server, VYRON offers to send it first: without it, the site would put another one, in the wrong place.
- **The files of the release**: *Join a file…*, at the same place, adds what people download (a package, a program). A file of keys or passwords is refused. The files go before the page: it is shown with all of them, or not at all. On GitLab, they are kept among the packages of the project and the page leads to them. A space or an accent in a name becomes a dot, as on GitHub.
- **Where these files come from**: for those a workflow step [made and kept](../../platform/artifacts.md), VYRON writes the step and the commit under them, and warns when it is not the one of the tag. A box adds `provenance.jsonl`, which tells it to those who download, with the commands and the tools. [What it holds](../../platform/provenance.md).
- **Checking a download**: `SHA256SUMS`, the list of their prints, goes with the files, unless you clear the box. If Git signs your commits already (`user.signingkey`), another box signs this list with the same key, SSH or OpenPGP; VYRON sees neither the key nor its password. Once all is downloaded in one folder: `sha256sum -c SHA256SUMS`, then `gpg --verify SHA256SUMS.asc SHA256SUMS`, or for SSH `ssh-keygen -Y verify -f signers -I nora@example.com -n file -s SHA256SUMS.sig < SHA256SUMS`, where `signers` holds the address and the public key.
- **Publishing the packages**: *Packages*, beside the page of the release, shows those of the project for crates.io, npm and PyPI. *See what would leave* makes them ready without sending anything, and shows each file; a file of keys stops everything. After your yes, the terminal sends them, with your account: VYRON sees neither token nor password. You must be on the tag, with no change waiting. [What is checked](../../platform/packages.md).

VYRON stops if the tag exists already, or if one of these files has changes you have not committed yet.

## An online project, without cloning it

*File › Open an Online Project…* opens a project in two ways:

- **From the list of yours**: *Choose from my projects…*, on GitHub, GitLab, Gitea, Forgejo, Bitbucket or Azure DevOps, company servers included. You connect your account once: VYRON opens the page of the site where a token is created, says which rights to choose, and you paste the token. Your projects are listed; type to search, `↑` `↓` and `Enter` to choose.
- **By its address**, on any Git server.

Choose a branch: the project opens like a folder. If it is very large, you can [download only some folders](#download-only-some-folders).

- **What is on your computer**: a light copy, without the history, that VYRON looks after. You have nothing to clone. It does not update by itself: you ask for it when you want. Your code runs here, not on the server.
- **What is not published exists only here.** Saving writes on this computer. The title of the window says how many files are not published.
- **Publish**: *File › Publish…*. Tick the files, read the differences, say what you changed, choose a new branch or that of the project. VYRON shows what will leave, and points out passwords and private files. It then opens in your browser the page where the branch is proposed.
- **Nothing is overwritten**: if someone changed the branch meanwhile, VYRON stops and lets you choose: bring these changes in, or publish on a new branch.
- **Bring in what changed online**: the button is in the Git view (or *Git: Pull*). Your work is copied aside first, then put together with that of the others. If the two do not go together, VYRON shows the files to settle: you keep your version, the online one, or you open the file. *Put my work back as it was* undoes it all, as long as you have not published since, nor downloaded more files of the project. If the branch was rewritten online, VYRON asks you before it changes anything.
- **Restricted mode**: until you trust the project, nothing it holds runs.
- **Tidy your projects**: *File › My Online Projects…* shows those kept on this computer, the space they take, and which ones have work that is not published. You open them, update them or remove them from here.
  - *Update* brings the latest version. If VYRON needs you to decide, it changes nothing and offers *Open and update*.
  - *Remove…* changes nothing online. VYRON refuses if the project has work that is not published, a document not saved yet included. It does not see text not saved in other programs: close them first. If it has files that Git ignores, or tags and notes made here, VYRON shows you the list, then moves the project to the Trash: the space is freed when you empty it. To have it back, restore it, then start VYRON again.
- **Have the history**: in the same window, *Get the whole history* downloads all the past commits of the branch. Hotspots, Knowledge Map, Secret History, the repository history and the author of each line then work in this project, once you trust it; some also need [all its files](#download-only-some-folders). For an old project it can take long; you can stop it.

To open a project by its address, VYRON uses what Git already uses, or an access token; the list of your projects takes a token. It is the same one for a whole site (on Azure DevOps, for one organization): it lists, opens and publishes. A token goes to the keychain of your computer, or is kept only until VYRON closes; never in a file. Give it these rights, and no more:

| Server | Rights of the token |
| --- | --- |
| GitHub | *Fine-grained token*, the projects VYRON may see, *Contents* in read and write; *Metadata* in read comes with it (*Workflows* too, to change the files of GitHub Actions; *Actions* in read to follow the CI of a private project, in write to run it again) |
| GitLab | `read_api` and `write_repository` (`read_api` and `read_repository` to read only); `write_repository` alone opens a project by its address, but does not allow seeing the list; `api` to run the CI again or make the page of a release |
| Gitea, Forgejo | `read:user` and `write:repository` (`read:user` and `read:repository` to read only) |
| Bitbucket (bitbucket.org) | an API token *with scopes*, for the app Bitbucket: `read:user:bitbucket`, `read:workspace:bitbucket`, `read:repository:bitbucket` and `write:repository:bitbucket` (without the last one to read only). An app password does not work |
| Bitbucket Data Center | *HTTP access token* of your account: *Project read* and *Repository write* (*Project read* and *Repository read* to read only) |
| Azure DevOps | *Personal access token*, for one organization only: *Code: Read & write* (*Code: Read* to read only) |
| Azure DevOps Server | the same right, with a token created on that server |

- **Bitbucket**: on bitbucket.org, the list only has the projects of your workspaces. If you were invited to a project of another workspace, open it by its address.
- **Azure DevOps**: a token is for one organization only. Give the address with its name, for example `https://dev.azure.com/my-organization`; another organization takes another token. On a company server, give the address of the collection, for example `https://server.example.com/tfs/DefaultCollection`. If your organization forbids tokens, open the project by its address, with *My own Git sign-in*.

**What is not tried yet**: real public projects of GitHub, GitLab and Gitea have been opened. The rest was only tried on imitation servers: connecting an account, downloading only some folders, publishing, bringing in what others changed, getting the whole history and downloading a large file of Git LFS, on all these sites; and even opening a project, on Forgejo, Bitbucket, Azure DevOps and the servers of companies.

*Accounts…*, in the window *Open an Online Project*, shows the sites connected and forgets them: VYRON then erases the token from this computer. It still exists on the site; a link leads to the page where it is deleted. In the keychain of the system, a token is under the name `VYRON`, with `git:` and the address of the site, for example `git:https://git.example.com` (on Azure DevOps, with the organization: `git:https://dev.azure.com/my-organization`).

**The large files of Git LFS** do not come with the project: opening one shows a page in its place, with its size and *Download*. You see how far the download is, and *Stop* stops it at once. Once here, the file opens as the others do. When others change a large file you have, VYRON tells you after the update that a new version can be downloaded.

- A large file you changed cannot be published yet: VYRON shows it in the window that publishes, and does not send it.
- VYRON does not download a large file that a program must transform, nor those a project keeps on another server than its own.

What VYRON does not do yet: bring the versions (tags), which Changelog Writer needs, publish a large file of Git LFS that changed, and download the submodules. Git 2.31 or later is needed.

The last ten copies of your work put aside stay in the project, under the names `refs/vyron/aside/` of Git.

### Download only some folders

For a very large project: you see everything, and download only what you need. If it is not that large, open it whole: nothing will be missing.

- **Choose**: once the branch is chosen, click *Choose folders…*. The project opens with only the files at its top. Tick the folders you want, then *Download*. VYRON says how many files they have; their size is not known beforehand.
- **Choose more later**: *File › Folders of the Online Project…*, or *Choose folders…* in the Git view. *Download everything* brings the rest.
- **The grey names with a cloud** are online only. Open one of these files: a page offers *Download* or *Download its folder*. VYRON never shows it empty, and refuses to create a file in its place.
- **The search and the tools** read only what is on your computer, and say how many files they miss. The agents are told too: they must not make these files again.
- **What needs all the files**: Knowledge Map, Code Timeline, Repo Weight, Secret History, the author of each line and the differences of an old commit. Use *Download everything* first. Knowledge Map, Secret History and the author of each line also need *Get the whole history*; Hotspots only needs the history.
- **Publish**: nothing is lost, what you did not download stays online as it is. If a program wrote in the place of a file you have never seen, VYRON does not publish it without you: *Download the online version and compare* shows the differences and keeps your version.
- **If the server cannot send a project in parts**, VYRON says so: open the project whole then, with the button beside.
- **If opening the whole project takes long**, VYRON offers *Stop and choose folders* when the server allows it. What was already received is lost.
- **The limits**: what is online only cannot be renamed, moved or deleted before it is downloaded. A program run here does not see these files: a build can fail. VYRON cannot remove a single folder once it is downloaded: to free the space, publish your work, remove the project (*File › My Online Projects…*), then open it again with *Choose folders…*. The large files of Git LFS do not come with *Download everything*: open the one you need, then *Download*.

## Put aside, look back

- The box at the head of the changes puts them aside (`git stash`); *Stashes* applies them again.
- *Git: Repository History* draws the commits as a graph. From a commit: make a branch, revert it, cherry-pick it, or *Rebase from here…*.
- `Ctrl+Alt+T` shows the story of a file, Git commits and local saves, to compare or put an old version back.
- *Git: Copy Link to Lines* gives a GitHub (GitLab, Bitbucket, Azure DevOps…) link to the selected lines.

## Conflicts

After a merge or a rebase, each conflict is coloured, and a bar keeps one side, the other, both, or asks the AI. A banner says what git is doing: *Continue*, *Skip this commit* or *Abort*.

## Several branches at once

`Ctrl+Alt+W` (*Parallel Workspaces*) keeps several branches open side by side, each in its own folder with its own tabs.
