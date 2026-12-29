// Package vyron is the SDK to write extensions of VYRON in Go.
//
// An extension is a WebAssembly module that VYRON runs in a sandbox: it sees
// nothing of the system, only what a command is run on, and may do only what
// its extension.toml asks and the person accepted.
//
//	package main
//
//	import (
//		"strings"
//
//		"github.com/maxlestage/VYRON/sdk/go/vyron"
//	)
//
//	func init() { vyron.Extension(run) }
//
//	func main() {}
//
//	func run(cx vyron.Context) vyron.Reply {
//		switch cx.Command {
//		case "upper":
//			return vyron.Replace(strings.ToUpper(cx.Selection))
//		}
//		return vyron.Reply{}
//	}
//
// Built with GOOS=wasip1 GOARCH=wasm go build -buildmode=c-shared, the .wasm
// goes beside the extension.toml, that says api = "1.8".
//
// There is no clock, no file, no network and no variable: a program that asks
// for one is told there is none, time does not go by, and what it writes on
// its outputs goes to the log of the extension.
package vyron

import (
	"encoding/json"
	"errors"
	"strings"
)

// The version of the interface this SDK writes extensions for, that their
// extension.toml says too.
const (
	APIMajor = 1
	APIMinor = 8
)

// Context is what a command is run on.
type Context struct {
	// Command is its id in the extension.toml.
	Command string `json:"command"`
	// Language is that of the document, as rust or python; empty for none.
	Language string `json:"language"`
	// Locale is the language of the interface, to write messages in: en, fr, es.
	Locale string `json:"locale"`
	// Selection is the selected text, or the word at the caret when nothing is
	// selected, which an answer then replaces. Needs editor.read.
	Selection string `json:"selection"`
	// Text is the whole document. Needs editor.read.
	Text string `json:"text"`
	// Path is that of the document in the project. Needs editor.read.
	Path string `json:"path"`
}

// SelectionOrText is the selection, or the whole document when it is empty.
func (cx Context) SelectionOrText() string {
	if cx.Selection != "" {
		return cx.Selection
	}
	return cx.Text
}

// Reply is what a command answers: nothing when it is empty.
type Reply struct {
	replace *string
	notify  string
}

// Replace puts a text in place of the selection, or at the caret. Needs
// editor.write.
func Replace(text string) Reply {
	return Reply{replace: &text}
}

// Notify shows a message. Needs notify.
func Notify(message string) Reply {
	return Reply{notify: message}
}

// AndNotify also shows a message.
func (r Reply) AndNotify(message string) Reply {
	r.notify = message
	return r
}

// written is the answer as VYRON reads it; nil for nothing to do.
func (r Reply) written() []byte {
	if r.replace == nil && r.notify == "" {
		return nil
	}
	said := map[string]string{}
	if r.replace != nil {
		said["replace_selection"] = *r.replace
	}
	if r.notify != "" {
		said["notify"] = r.notify
	}
	return inJSON(said)
}

// inJSON writes what is only made of texts, numbers and lists: it cannot fail.
func inJSON(v any) []byte {
	b, err := json.Marshal(v)
	if err != nil {
		panic(err)
	}
	return b
}

// the is the extension: what runs its commands.
var the func(Context) Reply

// Extension makes a function the extension. To call from an init: main is never
// run.
func Extension(run func(Context) Reply) {
	the = run
}

// ran runs a command on what VYRON sends.
func ran(sent []byte) []byte {
	var cx Context
	if the == nil {
		panic("no extension: func init() { vyron.Extension(run) }")
	}
	if err := json.Unmarshal(sent, &cx); err != nil {
		panic(err)
	}
	return the(cx).written()
}

// Log writes a line in the log of the extension.
func Log(line string) { hostLog(line) }

// Problem says what is wrong in the file the command was given, at a line
// counted from 1: a step of a workflow that runs the command does not pass, and
// shows it.
func Problem(line int, what string) { ProblemIn("", line, what) }

// ProblemIn is the same in another file of the project, by its path in it.
func ProblemIn(path string, line int, what string) { hostProblem(path, uint32(max(line, 0)), what) }

// Kind is how serious what a command finds is.
type Kind uint32

const (
	// KindWarning is something to look at, as all that says nothing of it.
	KindWarning Kind = 0
	// KindError has to be corrected.
	KindError Kind = 1
	// KindInfo is only to know: a step of a workflow passes with it.
	KindInfo Kind = 3
)

// Found is something a command found, at its exact place.
type Found struct {
	// Path is the file, by its path in the project; empty for the one the
	// command was given.
	Path string
	// Line is counted from 1.
	Line int
	// From is the first character of the line it is about, from 1, and To the
	// one after the last. 0 and 0 are the whole line.
	From, To int
	// Kind is how serious it is.
	Kind Kind
	// What is wrong.
	What string
}

// ProblemAt says what is wrong as Problem does, at its exact place in the line,
// and how serious it is. Needs api = "1.9".
func ProblemAt(f Found) {
	at := func(n int) uint32 { return uint32(max(n, 0)) }
	hostProblemAt(f.Path, at(f.Line), at(f.From), at(f.To), uint32(f.Kind), f.What)
}

// Why something was not done.
var (
	// ErrRefused: the extension.toml has not the permission.
	ErrRefused = errors.New("the extension has not the permission")
	// ErrNotFound: there is no such file in the project, or no project.
	ErrNotFound = errors.New("no such file in the project")
	// ErrTooBig: the file, the panel or the request is too large.
	ErrTooBig = errors.New("too large")
	// ErrNoProject: something is asked of the project, and none is open.
	ErrNoProject = errors.New("no project is open")
	// ErrFull: 1 MiB and 1,000 texts are kept already.
	ErrFull = errors.New("there is no room left")
	// ErrBadName: the name is empty, longer than 200 bytes, or has an end of
	// line.
	ErrBadName = errors.New("this cannot be a name")
)

// ReadFile reads a file of the open project, by its path in it. Needs
// project.read.
func ReadFile(path string) (string, error) {
	text, why := hostReadFile(path)
	switch {
	case why == -1:
		return "", ErrRefused
	case why == -3:
		return "", ErrTooBig
	case why < 0:
		return "", ErrNotFound
	}
	return text, nil
}

// Files are those of the open project, by their paths in it, as ReadFile takes
// them: 20,000 at most, but those the settings of VYRON leave out and those that
// keep secrets. Needs project.read, and api = "1.9".
func Files() ([]string, error) {
	list, why := hostFiles()
	switch {
	case why == -1:
		return nil, ErrRefused
	case why < 0:
		return nil, ErrNotFound
	}
	return strings.FieldsFunc(list, func(r rune) bool { return r == '\n' }), nil
}

// Place is where texts are kept.
type Place uint32

const (
	// Everywhere is for every project.
	Everywhere Place = 0
	// Project is for the one open: another does not see it.
	Project Place = 1
)

// keeps says why nothing was kept, by the number VYRON answers.
func keeps(why int64) error {
	switch {
	case why >= 0:
		return nil
	case why == -1:
		return ErrRefused
	case why == -5:
		return ErrFull
	case why == -6:
		return ErrBadName
	}
	return ErrNoProject
}

// Kept is the text kept by this name by an earlier command, and whether there
// is one. Needs storage, as all that keeps something.
func (p Place) Kept(name string) (string, bool, error) {
	text, why := hostKept(p, name)
	if why == -2 {
		return "", false, nil
	}
	return text, why >= 0, keeps(why)
}

// Keep keeps a text for the next commands, once this one has answered.
func (p Place) Keep(name, text string) error { return keeps(hostKeep(p, name, text)) }

// Forget forgets the text kept by this name.
func (p Place) Forget(name string) error { return keeps(hostForget(p, name)) }

// Names are those of the texts kept, in their order.
func (p Place) Names() ([]string, error) {
	text, why := hostNames(p)
	if why < 0 && why != -2 {
		return nil, keeps(why)
	}
	return strings.FieldsFunc(text, func(r rune) bool { return r == '\n' }), nil
}
