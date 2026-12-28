// Built with the SDK of API 1.8, the day it was the last one.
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
		vyron.Problem(1, "looked at")
		return vyron.Replace(strings.ToUpper(cx.Selection)).AndNotify(cx.Locale + " " + cx.Path)
	case "files":
		return vyron.Notify(read("notes.md") + " | " + read("../out.md"))
	case "keep":
		if err := vyron.Everywhere.Keep("list", cx.Selection); err != nil {
			return vyron.Notify(err.Error())
		}
		text, _, _ := vyron.Everywhere.Kept("list")
		return vyron.Notify(text)
	}
	err := vyron.Panel{
		Title: "Eight things",
		Items: []vyron.Item{
			vyron.Heading("What there is"),
			vyron.Field("what", "What").Holds("milk").Runs("show", ""),
			vyron.Row("Notes").Opens("notes.md", 1),
		},
	}.Show()
	if err != nil {
		return vyron.Notify(err.Error())
	}
	return vyron.Notify(vyron.Pressed() + " " + vyron.Held("what"))
}

func read(path string) string {
	text, err := vyron.ReadFile(path)
	if err != nil {
		return "refused"
	}
	return text
}
