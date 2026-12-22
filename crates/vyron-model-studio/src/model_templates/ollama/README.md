# {name}

A model of your own, built from a base model with [Ollama](https://ollama.com): its
character (`SYSTEM`), its settings (`PARAMETER`) and a few example answers (`MESSAGE`)
live in `Modelfile`.

```sh
ollama create {name} -f Modelfile   # build it (again after each change)
ollama run {name}                   # talk to it
```

To start from weights you trained yourself (for instance with the LoRA template), point
`FROM` to a `.gguf` file, or add `ADAPTER ./adapter` for a LoRA adapter.

VYRON's assistant can use it: Preferences › AI › Ollama, model `{name}`.
