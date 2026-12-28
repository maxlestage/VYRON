# An extension in Go

**English** · [Français](../fr/extension-in-go.md) · [Español](../es/extension-in-go.md) · [All guides](../../../README.md#guides)

Go builds extensions as Rust does, with the same permissions, the same limits and the same panels. To begin: [Your first extension](first-extension.md).

## Create it

```sh
vyron --new-go-extension my-words
vyron --build-extension my-words
vyron --try-extension my-words upper names.txt
```

You need [Go](https://go.dev/dl/); the first build downloads the SDK from the repository of VYRON and writes it in `go.mod`. `extension.toml` says `api = "1.8"`: an older VYRON will say that it must be updated.

## The program

```go
package main

import (
	"strings"

	"github.com/maxlestage/VYRON/sdk/go/vyron"
)

func init() { vyron.Extension(run) }

func main() {}

func run(cx vyron.Context) vyron.Reply {
	switch cx.Command {
	case "upper":
		return vyron.Replace(strings.ToUpper(cx.Selection))
	}
	return vyron.Reply{}
}
```

`vyron.Extension` is called in `init`: VYRON never runs `main`. Each command starts from a new program; to find a value again, it must be kept.

## What the SDK gives

- `Replace`, `Notify` and `AndNotify`: the answer.
- `ReadFile`: a file of the project, with `project.read`.
- `Everywhere.Keep`, `Kept`, `Forget` and `Names`, or `Project.…` for the open project, with `storage`.
- `Panel{…}.Show`, `Held` and `Pressed`: [a panel](extension-panels.md), with `panel`.
- `Problem` and `ProblemIn`: [what it finds](extension-checks.md).
- `Get`, `Post` and `Call`: [its service](extension-services.md), with `service`.
- `Log`, or `fmt.Println`: its log.

Outside VYRON, `go test` runs your tests as usual: what you keep stays in memory, and there is no project nor service.

## An empty system

Go builds its programs for a system. The one VYRON gives them has nothing:

- **no file**, no folder, no variable, no argument, no network: `os.ReadFile` and `net.Dial` answer an error. The project goes through `ReadFile`, the service through `Get`;
- **time does not go by**: `time.Now` is in 1970, and `time.Sleep` returns at once. A time limit written in Go is then of no use: it is VYRON that stops a command that is too long;
- **chance is real**: `crypto/rand` comes from your computer. Go uses it even when you do not ask: a workflow then does a step made by an extension in Go again each time.

A `panic` stops the command: its first line is shown, the rest is in the log.

## Its size

A program in Go brings its runtime: about 2 MiB, and 4 MiB with `fmt` and JSON, against 30 KiB in Rust. The first command waits for VYRON to prepare the module; the next ones start at once.
