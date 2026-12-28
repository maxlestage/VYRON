package vyron

import (
	"encoding/json"
	"errors"
	"strconv"
)

// Answer is what the service answered.
type Answer struct {
	Status int
	// Type is what the answer is, as application/json.
	Type string
	Body string
}

// Good is whether the service did what it was asked.
func (a Answer) Good() bool { return a.Status >= 200 && a.Status < 300 }

// Get asks a path of the one service of the extension, that its extension.toml
// says and the person read before installing it. VYRON makes the request, and
// puts the key of the person in it: the extension never has it. Needs service.
func Get(path string) (Answer, error) { return Call("GET", path, "", "") }

// Post sends JSON to a path of the service.
func Post(path, json string) (Answer, error) { return Call("POST", path, json, "") }

// Call makes any request to the service, with a body of this type; without
// one, it is JSON.
func Call(method, path, body, kind string) (Answer, error) {
	asked := map[string]string{"method": method, "path": path}
	if body != "" {
		asked["body"] = body
	}
	if kind != "" {
		asked["type"] = kind
	}
	text, why := hostCall(string(inJSON(asked)))
	switch {
	case why == -1:
		return Answer{}, ErrRefused
	case why < 0:
		return Answer{}, ErrTooBig
	}
	return read(text)
}

func read(text string) (Answer, error) {
	said := map[string]string{}
	if err := json.Unmarshal([]byte(text), &said); err != nil {
		return Answer{}, err
	}
	if why := said["error"]; why != "" {
		return Answer{}, errors.New(why)
	}
	status, _ := strconv.Atoi(said["status"])
	return Answer{Status: status, Type: said["type"], Body: said["body"]}, nil
}
