//go:build !wasip1

package vyron

import (
	"slices"
	"strings"
)

// Outside VYRON, in the tests of an extension: no project, no panel and no
// service, and what is kept is for the program of the test.

var keptHere = map[Place]map[string]string{}

func badName(name string) bool {
	return name == "" || len(name) > 200 || strings.ContainsFunc(name, func(r rune) bool { return r < ' ' })
}

func hostLog(string)                      {}
func hostProblem(string, uint32, string)  {}
func hostReadFile(string) (string, int64) { return "", -2 }
func hostFiles() (string, int64)          { return "", -2 }

func hostProblemAt(string, uint32, uint32, uint32, uint32, string) {}

func hostKept(p Place, name string) (string, int64) {
	text, there := keptHere[p][name]
	if !there {
		return "", -2
	}
	return text, 0
}

func hostKeep(p Place, name, text string) int64 {
	if badName(name) {
		return -6
	}
	if keptHere[p] == nil {
		keptHere[p] = map[string]string{}
	}
	keptHere[p][name] = text
	return 0
}

func hostForget(p Place, name string) int64 {
	if badName(name) {
		return -6
	}
	delete(keptHere[p], name)
	return 0
}

func hostNames(p Place) (string, int64) {
	var names []string
	for name := range keptHere[p] {
		names = append(names, name)
	}
	slices.Sort(names)
	return strings.Join(names, "\n"), 0
}

func hostShow(string) int64            { return 0 }
func hostField(string) (string, int64) { return "", -2 }
func hostPressed() (string, int64)     { return "", -2 }
func hostCall(string) (string, int64)  { return "", -1 }
