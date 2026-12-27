# Everyday tools

**English** · [Français](../fr/everyday-tools.md) · [Español](../es/everyday-tools.md) · [All guides](../../../README.md#guides)

All of them are in the *Tools* menu and the palette.

| Tool | Key | For |
| --- | --- | --- |
| Regex Lab | | try a regular expression on your text, read it in words, copy it for Rust, JavaScript or Python |
| Data Viewer | `Ctrl+Alt+D` | a CSV, TSV or JSON file as a table, with the statistics of each column |
| Log Lens | `Ctrl+Alt+L` | a log by level and time, similar messages grouped, followed as it grows |
| Env Inspector | `Ctrl+Alt+V` | the `.env` files side by side with the variables the code reads |
| Code Playground | `Ctrl+Alt+X` | run a piece of code without a project |
| Color Studio | `Ctrl+Alt+C` | every colour of the project, their contrast, the near twins |
| Unicode Guard | `Ctrl+Alt+I` | the characters that are not what they look like |
| Port Monitor | | which program listens on which port, and the clashes |

## HTTP requests

A `.http` or `.rest` file has a **Send** pill on each request (or `Ctrl+Alt+Enter`). The response shows in the *HTTP* tab of the bottom panel. Variables (`{{host}}`), environments (`http-client.env.json`) and the response of another request (`{{login.response.body.$.token}}`) are filled in. A variable of your system (`{{$processEnv TOKEN}}`) is only sent once you agree: the request is shown to you first, with where it goes.

So it is when a request sends a private file (`< ./file`), such as a `.env` or a key, or a file that is not in the project: your yes is for that file and that server, until you leave the project.

## Games and models

- *Game Studio* recognises Godot, Bevy, macroquad, LÖVE, Phaser, Pygame, Unity or Unreal, runs the game, shows the scenes and assets, and writes a small game to start from.
- *Model Studio* reads a model file without running it (and says whether a pickle holds dangerous code), works out the memory a model needs, checks a dataset and reads training curves.

## Databases

See [Databases](databases.md).
