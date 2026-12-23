# Understand a project

**English** · [Français](../fr/understand-a-project.md) · [Español](../es/understand-a-project.md) · [All guides](../../../README.md#guides)

These tools read the project on your computer. The welcome screen of an open project starts with its health and opens *Hotspots*, *Knowledge Map*, *Project Memory* and the agent in one click. The *Understand* menu gathers all these views; those marked *Tools* are in the menu next to it, and the palette knows them all.

## Where to start

*Understand › Project Health* sums it all up, in the order to deal with it: secrets left in the code, dependencies with a known flaw, failing tests, files nobody still around knows… Each step names its files, opens its tool, and a grade from A to E sums it up.

## The code and its history

| Tool | Key | What it shows |
| --- | --- | --- |
| Code Timeline | `Ctrl+Alt+T` | every version of a file, from Git and your saves |
| Hotspots | | the files both big and often changed |
| Knowledge Map | `Ctrl+Alt+H` | who knows which code, and the bus factor |
| Project Graph | `Ctrl+Alt+P` | the files and their imports, with the cycles |
| Code Radar | `Ctrl+Alt+R` | the `TODO`s and `FIXME`s with their age, and forgotten secrets |
| Repo Weight | | what makes the repository heavy, and what to do |

## Dependencies and builds

- *Dependency Guardian* (`Ctrl+Alt+G`): each dependency, its latest version and its known flaws; *Export the SBOM* writes a CycloneDX file.
- *Visual Pipeline* (*Tools*): the CI of the project drawn as a graph, with its last run on GitHub.
- *Changelog Writer* (*Tools*, `Ctrl+Alt+Y`): the commits since the last tag, sorted into a changelog.

## Share what you know

- *Project Memory* (`Ctrl+Alt+M`): notes and decisions, for the project or pinned to a line (`Ctrl+Alt+K`), kept in `.vyron/memory.json`. The assistant reads them.
- *Code Tours* (`Ctrl+Alt+O`): a walk through the code, step by step, kept in `.tours/`.
- *Work Journal* (*Tools*, `Ctrl+Alt+A`): your days, kept on your computer; the stand-up is written for you.
