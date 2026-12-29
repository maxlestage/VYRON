# Deploy, and go back

**English** · [Français](../fr/deploy.md) · [Español](../es/deploy.md) · [All guides](../../../README.md#guides)

A workflow can put your project online, or copy it to where it is used. VYRON shows you what is about to go, waits for your yes, and remembers which version is in place. No service is imposed: these are your own commands.

## Say where it goes

In `vyron.workflow.toml`, at the root of the project:

```toml
format = 1

[[workflow]]
id = "online"
name = "Put online"
target = "production"
address = "https://shop.example.com"
back = "undo"

[[workflow.step]]
id = "tests"
run = "npm test"

[[workflow.step]]
id = "send"
run = "sh scripts/deploy.sh"

[[workflow]]
id = "undo"
name = "Go back"

[[workflow.step]]
id = "put-back"
run = "sh scripts/put-back.sh"
```

- `target` names the target. You can have several, “staging” and “production” for example, each with its own workflow.
- `address` is the page to open to see the result. It is optional.
- `back` names the workflow that puts an older version back. It is optional too: some targets do not allow it.

Your commands receive three variables: `VYRON_TARGET`, `VYRON_COMMIT` and `VYRON_VERSION`, the tag of that commit. An unknown value is empty. To go back, they are those of the version you chose: it is up to your command to fetch it.

### Start from a model

*Tools › Workflows › Add a deployment…* offers the commands of several services: Cloudflare Workers, Docker Compose, Firebase, Fly.io, HOSTRIX, Kubernetes, Netlify, Vercel, or the copy of a folder by SSH. The one whose file is in your project, `fly.toml` for instance, comes first.

- VYRON shows you the lines, then adds them to the file. Nothing is run, and *Undo the change* takes them away.
- Read them again: the name of the application, the folder or the address of the server are yours to adapt.
- The service itself is not in VYRON: install its program and sign in as it asks. Otherwise, remove the `#` before `keys`: VYRON will ask for the key and keep it in the keychain.
- Only the model of HOSTRIX can put back an older version. For the others, write the workflow and name it in `back`.

## Deploy

1. Open *Tools › Workflows* and choose it. Under its name: the target, what is in place there and since when.
2. *Deploy…* shows what would go: the version, the commits more, those that would be gone, and the changed files that are in no commit.
3. *Deploy now* runs all the steps. If the project changed since the question, nothing goes and VYRON asks again.

A deployment never starts by itself, and does not go on from the middle. If it fails or stops on the way, VYRON says that what is in place is not certain.

## Go back to an older version

*Deployments* shows those of the project, from the last to the first. *Go back to it…*, beside a version that had succeeded, asks the same question, then runs the workflow named by `back`.

## What to know

- VYRON knows only what went from this computer, the last five hundred deployments. It does not look at the target: if someone else deploys there, it does not know.
- “Succeeded” means that your commands ended without an error. Add a step that checks the page, if you can.
- The key of a server is given with `keys`, never in the file: see [Run and debug](run-and-debug.md).
- What goes is what is in the folder. A file you change while it is being sent may go too.
