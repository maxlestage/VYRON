// Stands between VYRON and Delve in the container of a project. Delve speaks
// on a connection, and a container only lends the streams of a program: this
// one hands on what comes by its own.
//
// VYRON builds it there, with the Go of the project. Delve calls it at a
// place that only the person of the container can enter.
package main

import (
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"path/filepath"
)

func main() {
	code, err := relay(os.Args[1:])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
	}
	os.Exit(code)
}

// relay starts the debugger given, and speaks for it until it leaves.
func relay(words []string) (int, error) {
	if len(words) == 0 {
		return 2, errors.New("no debugger is given")
	}
	folder, err := os.MkdirTemp("", "vyron-")
	if err != nil {
		return 1, err
	}
	defer os.RemoveAll(folder)
	place := filepath.Join(folder, "d")
	line, err := net.Listen("unix", place)
	if err != nil {
		return 1, err
	}
	delve := exec.Command(words[0], append(words[1:], "--client-addr=unix:"+place)...)
	delve.Stderr = os.Stderr
	if err := delve.Start(); err != nil {
		return 1, err
	}
	said := make(chan struct{})
	go func() {
		defer close(said)
		call, err := line.Accept()
		if err != nil {
			return
		}
		go func() {
			io.Copy(call, os.Stdin)
			call.(*net.UnixConn).CloseWrite()
		}()
		io.Copy(os.Stdout, call)
	}()
	err = delve.Wait()
	// It will not call any more, and what it said last is on its way.
	line.Close()
	<-said
	var left *exec.ExitError
	if errors.As(err, &left) && left.ExitCode() > 0 {
		return left.ExitCode(), nil
	}
	if err != nil {
		return 1, err
	}
	return 0, nil
}
