// An extension that does all one may do, and asks for what it is not to have.
package main

import (
	"bytes"
	"crypto/rand"
	"fmt"
	"net"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/maxlestage/VYRON/sdk/go/vyron"
)

func init() { vyron.Extension(run) }

func main() {}

func run(cx vyron.Context) vyron.Reply {
	switch cx.Command {
	case "upper":
		return vyron.Replace(strings.ToUpper(cx.Selection)).AndNotify(cx.Locale + " " + cx.Path)
	case "count":
		return count()
	case "panel":
		return panel()
	case "check":
		fmt.Println("looked")
		vyron.Problem(3, "no milk")
	case "read":
		return vyron.Notify(read("a.txt") + "|" + read("../a.txt"))
	case "system":
		return vyron.Notify(system())
	case "panics":
		panic("no milk")
	case "loops":
		for n := 0; ; n++ {
			if n < 0 {
				break
			}
		}
	case "grows":
		var all [][]byte
		for {
			all = append(all, make([]byte, 1<<20))
		}
	}
	return vyron.Reply{}
}

func count() vyron.Reply {
	text, _, err := vyron.Everywhere.Kept("count")
	if err != nil {
		return vyron.Notify(err.Error())
	}
	n, _ := strconv.Atoi(text)
	if err := vyron.Everywhere.Keep("count", strconv.Itoa(n+1)); err != nil {
		return vyron.Notify(err.Error())
	}
	return vyron.Notify(strconv.Itoa(n + 1))
}

func panel() vyron.Reply {
	err := vyron.Panel{
		Title: vyron.Pressed() + " " + vyron.Held("what"),
		Items: []vyron.Item{
			vyron.Said(vyron.Quiet, "two"),
			vyron.Heading("list"),
			vyron.Line(),
			vyron.Field("what", "What").Holds("").Runs("panel", ""),
			vyron.Check("all", "All").Ticked(true),
			vyron.Choice("shop", "Shop", "Here", "There").Holds("There"),
			vyron.Button("Add", "panel", "add"),
			vyron.Row("Milk").Detail("2 litres").Opens("a.txt", 1),
		},
	}.Show()
	if err != nil {
		return vyron.Notify(err.Error())
	}
	return vyron.Reply{}
}

func read(path string) string {
	text, err := vyron.ReadFile(path)
	if err != nil {
		return err.Error()
	}
	return text
}

// system says what of the machine can be reached: nothing.
func system() string {
	var found []string
	is := func(what string, there bool) {
		if there {
			found = append(found, what)
		}
	}
	_, err := os.ReadFile("/etc/passwd")
	is("a file", err == nil)
	is("a file to write", os.WriteFile("a.txt", nil, 0o600) == nil)
	_, err = os.ReadDir(".")
	is("a folder", err == nil)
	_, err = net.DialTimeout("tcp", "127.0.0.1:80", time.Second)
	is("the network", err == nil)
	is("a variable", len(os.Environ()) > 0)
	is("an argument", len(os.Args) > 0 && os.Args[0] != "")
	now := time.Now()
	is("the time", now.Year() != 1970)
	time.Sleep(time.Hour)
	is("a sleep of no time", time.Since(now) < time.Hour)
	a, b := make([]byte, 32), make([]byte, 32)
	rand.Read(a)
	rand.Read(b)
	is("no chance", bytes.Equal(a, b))
	if len(found) == 0 {
		return "nothing"
	}
	return strings.Join(found, ", ")
}
