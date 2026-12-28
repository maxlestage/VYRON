package vyron

import (
	"errors"
	"testing"
)

func same(t *testing.T, got, want string) {
	t.Helper()
	if got != want {
		t.Errorf("got %s\nwant %s", got, want)
	}
}

func TestACommandAnswers(t *testing.T) {
	Extension(func(cx Context) Reply {
		switch cx.Command {
		case "upper":
			return Replace(cx.SelectionOrText() + "!").AndNotify(cx.Locale)
		case "empty":
			return Replace("")
		}
		return Reply{}
	})
	run := func(sent string) string { return string(ran([]byte(sent))) }
	same(t, run(`{"command":"upper","locale":"fr","selection":"é \"a\"\n","text":"b","path":null}`),
		`{"notify":"fr","replace_selection":"é \"a\"\n!"}`)
	same(t, run(`{"command":"upper","locale":"fr","selection":null,"text":"b"}`),
		`{"notify":"fr","replace_selection":"b!"}`)
	// To erase the selection is something to do; to answer nothing is not.
	same(t, run(`{"command":"empty"}`), `{"replace_selection":""}`)
	same(t, run(`{"command":"other"}`), "")
}

func TestAPanelIsWritten(t *testing.T) {
	p := Panel{Title: "Two", Items: []Item{
		Text("a"),
		Check("all", "All").Ticked(false),
		Row("Milk").Runs("open", "1").Opens("a.txt", 3),
	}}
	same(t, string(p.written()), `{"title":"Two","items":[{"text":"a"},`+
		`{"check":"all","label":"All","on":false},`+
		`{"line":3,"opens":"a.txt","row":"Milk","runs":"open","with":"1"}]}`)
	same(t, string(Panel{Title: "None"}.written()), `{"title":"None","items":[]}`)
}

func TestWhatIsKeptOutsideVyron(t *testing.T) {
	if _, there, err := Everywhere.Kept("a"); there || err != nil {
		t.Error(there, err)
	}
	if err := errors.Join(Everywhere.Keep("b", "2"), Everywhere.Keep("a", "1")); err != nil {
		t.Error(err)
	}
	if text, there, err := Everywhere.Kept("a"); text != "1" || !there || err != nil {
		t.Error(text, there, err)
	}
	if _, there, _ := Project.Kept("a"); there {
		t.Error("a project is not everywhere")
	}
	names, err := Everywhere.Names()
	if len(names) != 2 || names[0] != "a" || err != nil {
		t.Error(names, err)
	}
	if err := Everywhere.Forget("a"); err != nil {
		t.Error(err)
	}
	if err := Everywhere.Keep("", "x"); !errors.Is(err, ErrBadName) {
		t.Error(err)
	}
}

func TestAnAnswerOfTheService(t *testing.T) {
	a, err := read(`{"status":"201","type":"application/json","body":"{}"}`)
	if err != nil || !a.Good() || a.Body != "{}" {
		t.Error(a, err)
	}
	if _, err := read(`{"error":"no answer"}`); err == nil || err.Error() != "no answer" {
		t.Error(err)
	}
	if _, err := Get("/a"); !errors.Is(err, ErrRefused) {
		t.Error(err)
	}
}
