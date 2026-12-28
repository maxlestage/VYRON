package vyron

// Panel is what an extension shows beside the code: it says what is in it, and
// VYRON draws it, in the colours, the size and the language of the person.
// Needs the permission panel, and panel = "…" in the extension.toml, the
// command that describes it.
type Panel struct {
	Title string `json:"title"`
	Items []Item `json:"items"`
}

// Item is one thing a panel shows, from top to bottom. The functions below make
// them.
type Item map[string]any

// Tone is how a text is said.
type Tone string

const (
	Quiet   Tone = "quiet"
	Good    Tone = "good"
	Warning Tone = "warning"
)

// Text says something.
func Text(text string) Item { return Item{"text": text} }

// Said says something in a tone.
func Said(tone Tone, text string) Item { return Item{"text": text, "tone": tone} }

// Heading is the title of what follows.
func Heading(text string) Item { return Item{"heading": text} }

// Line sets apart what is above and below.
func Line() Item { return Item{"line": true} }

// Button runs a command, that is told with by Pressed.
func Button(label, command, with string) Item {
	return Item{"button": label, "runs": command, "with": with}
}

// Row is one of a list; Detail, Runs and Opens say more of it.
func Row(label string) Item { return Item{"row": label} }

// Field is one to type in. Value, OnEnter say more of it.
func Field(name, label string) Item { return Item{"field": name, "label": label} }

// Check is a box to tick: Pressed of it is true or false.
func Check(name, label string) Item { return Item{"check": name, "label": label} }

// Choice is a choice of one among several.
func Choice(name, label string, of ...string) Item {
	return Item{"choice": name, "label": label, "of": of}
}

func (i Item) and(name string, value any) Item {
	i[name] = value
	return i
}

// Detail is said beside a row, in small.
func (i Item) Detail(text string) Item { return i.and("detail", text) }

// Runs is the command a click on a row runs, or Enter in a field.
func (i Item) Runs(command, with string) Item {
	i = i.and("runs", command)
	if with != "" {
		i = i.and("with", with)
	}
	return i
}

// Opens is the file of the project a click on a row opens, and its line.
func (i Item) Opens(path string, line int) Item { return i.and("opens", path).and("line", line) }

// Holds is what a field or a choice is to hold: without it, what the person put
// there stays.
func (i Item) Holds(value string) Item { return i.and("value", value) }

// Ticked is whether a box is to be ticked.
func (i Item) Ticked(on bool) Item { return i.and("on", on) }

// Show shows the panel, in place of the one there.
func (p Panel) Show() error {
	switch hostShow(string(p.written())) {
	case 0:
		return nil
	case -3:
		return ErrTooBig
	}
	return ErrRefused
}

func (p Panel) written() []byte {
	if p.Items == nil {
		p.Items = []Item{}
	}
	return inJSON(p)
}

// Held is what a field of the panel holds, "true" or "false" for a box; empty
// when the command was not run from the panel.
func Held(name string) string {
	text, _ := hostField(name)
	return text
}

// Pressed is what was clicked in the panel, as its with says it; empty when the
// command was not run from it.
func Pressed() string {
	text, _ := hostPressed()
	return text
}
