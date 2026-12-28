# Una extensión en Go

[English](../en/extension-in-go.md) · [Français](../fr/extension-in-go.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Go construye extensiones como Rust, con los mismos permisos, los mismos límites y los mismos paneles. Para empezar: [Tu primera extensión](first-extension.md).

## Crearla

```sh
vyron --new-go-extension mis-palabras
vyron --build-extension mis-palabras
vyron --try-extension mis-palabras upper nombres.txt
```

Necesitas [Go](https://go.dev/dl/); la primera construcción descarga el SDK del repositorio de VYRON y lo escribe en `go.mod`. `extension.toml` dice `api = "1.8"`: un VYRON más antiguo dirá que hay que actualizarlo.

## El programa

```go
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
		return vyron.Replace(strings.ToUpper(cx.Selection))
	}
	return vyron.Reply{}
}
```

`vyron.Extension` se llama en `init`: VYRON nunca ejecuta `main`. Cada comando parte de un programa nuevo; para encontrar de nuevo un valor, hay que guardarlo.

## Lo que da el SDK

- `Replace`, `Notify` y `AndNotify`: la respuesta.
- `ReadFile`: un archivo del proyecto, con `project.read`.
- `Everywhere.Keep`, `Kept`, `Forget` y `Names`, o `Project.…` para el proyecto abierto, con `storage`.
- `Panel{…}.Show`, `Held` y `Pressed`: [un panel](extension-panels.md), con `panel`.
- `Problem` y `ProblemIn`: [lo que encuentra](extension-checks.md).
- `Get`, `Post` y `Call`: [su servicio](extension-services.md), con `service`.
- `Log`, o `fmt.Println`: su registro.

Fuera de VYRON, `go test` ejecuta tus pruebas como siempre: lo que guardas se queda en memoria, y no hay proyecto ni servicio.

## Un sistema vacío

Go construye sus programas para un sistema. El que VYRON les da no tiene nada:

- **ningún archivo**, ninguna carpeta, ninguna variable, ningún argumento, ninguna red: `os.ReadFile` y `net.Dial` responden un error. El proyecto pasa por `ReadFile`, el servicio por `Get`;
- **el tiempo no pasa**: `time.Now` está en 1970, y `time.Sleep` vuelve enseguida. Un límite de tiempo escrito en Go no sirve, pues, de nada: es VYRON quien detiene un comando demasiado largo;
- **el azar es de verdad**: `crypto/rand` viene de tu ordenador. Go lo usa aunque no lo pidas: un flujo repite, pues, cada vez un paso hecho por una extensión en Go.

Un `panic` detiene el comando: se muestra su primera línea, el resto está en el registro.

## Su tamaño

Un programa en Go trae su motor: unos 2 MiB, y 4 MiB con `fmt` y JSON, frente a 30 KiB en Rust. El primer comando espera a que VYRON prepare el módulo; los siguientes salen enseguida.
