//go:build wasip1

package vyron

import "unsafe"

// given are the bytes VYRON writes in, by their address: kept until they are
// taken, so that they are not given to something else meanwhile.
var given = map[uint32][]byte{}

// answered is the last answer, kept while VYRON reads it.
var answered []byte

//go:wasmexport vyron_api
func api() uint32 { return APIMajor<<16 | APIMinor }

//go:wasmexport vyron_alloc
func alloc(n uint32) uint32 {
	b := make([]byte, max(n, 1))
	at := uint32(uintptr(unsafe.Pointer(&b[0])))
	given[at] = b
	return at
}

//go:wasmexport vyron_run
func run(at, n uint32) uint64 {
	answered = ran(take(at, n))
	if len(answered) == 0 {
		return 0
	}
	return uint64(uintptr(unsafe.Pointer(&answered[0])))<<32 | uint64(len(answered))
}

// take takes the bytes VYRON wrote.
func take(at, n uint32) []byte {
	b := given[at]
	delete(given, at)
	return b[:n]
}

// taken is the text VYRON answers, or the number that says why there is none.
func taken(packed int64) (string, int64) {
	if packed < 0 {
		return "", packed
	}
	return string(take(uint32(packed>>32), uint32(packed))), 0
}

//go:wasmimport vyron log
func vyronLog(line string)

//go:wasmimport vyron read_file
func vyronReadFile(path string) int64

//go:wasmimport vyron kept_get
func vyronKeptGet(place uint32, name string) int64

//go:wasmimport vyron kept_set
func vyronKeptSet(place uint32, name, text string) int64

//go:wasmimport vyron kept_forget
func vyronKeptForget(place uint32, name string) int64

//go:wasmimport vyron kept_names
func vyronKeptNames(place uint32) int64

//go:wasmimport vyron panel_show
func vyronPanelShow(json string) int64

//go:wasmimport vyron panel_field
func vyronPanelField(name string) int64

//go:wasmimport vyron panel_pressed
func vyronPanelPressed() int64

//go:wasmimport vyron problem
func vyronProblem(path string, line uint32, what string)

//go:wasmimport vyron problem_at
func vyronProblemAt(path string, line, from, to, kind uint32, what string)

//go:wasmimport vyron list_files
func vyronListFiles() int64

//go:wasmimport vyron service_call
func vyronServiceCall(json string) int64

func hostLog(line string)                               { vyronLog(line) }
func hostProblem(path string, line uint32, what string) { vyronProblem(path, line, what) }
func hostReadFile(path string) (string, int64)          { return taken(vyronReadFile(path)) }
func hostKept(p Place, name string) (string, int64)     { return taken(vyronKeptGet(uint32(p), name)) }
func hostKeep(p Place, name, text string) int64         { return vyronKeptSet(uint32(p), name, text) }
func hostForget(p Place, name string) int64             { return vyronKeptForget(uint32(p), name) }
func hostNames(p Place) (string, int64)                 { return taken(vyronKeptNames(uint32(p))) }
func hostShow(json string) int64                        { return vyronPanelShow(json) }
func hostField(name string) (string, int64)             { return taken(vyronPanelField(name)) }
func hostPressed() (string, int64)                      { return taken(vyronPanelPressed()) }
func hostProblemAt(path string, line, from, to, kind uint32, what string) {
	vyronProblemAt(path, line, from, to, kind, what)
}
func hostFiles() (string, int64)           { return taken(vyronListFiles()) }
func hostCall(json string) (string, int64) { return taken(vyronServiceCall(json)) }
