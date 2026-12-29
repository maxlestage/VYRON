# Tu primera extensión

[English](../en/first-extension.md) · [Français](../fr/first-extension.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

De una carpeta vacía a un catálogo, en un terminal. Las pruebas de VYRON repiten cada paso, tal como está escrito aquí. Lo que más puede hacer una extensión está en [Escribir una extensión](write-an-extension.md).

## Dónde está el comando

`vyron` es el propio programa de VYRON. Si el terminal no lo encuentra, da su ruta entera: en macOS, `/Applications/VYRON.app/Contents/MacOS/vyron`; en los demás, el archivo `vyron` (`vyron.exe`) de la carpeta donde lo pusiste. En Windows, un programa con ventana no escribe nada en el símbolo del sistema: añade `2>&1 | more` al final de cada comando para leer lo que dice.

## Crearla

```sh
vyron --new-extension mis-palabras
```

VYRON escribe dos archivos en una carpeta nueva, y nada si ya hay algo en ella: `extension.toml` dice lo que es la extensión, sus comandos y sus permisos, y `main.ry` es su programa, en Rythme. Funciona tal cual, y no hay nada más que instalar.

Para empezar en Rust, `vyron --new-rust-extension mis-palabras`. Entonces necesitas [Rust](https://rustup.rs) 1.100 o posterior, y una vez `rustup target add wasm32-unknown-unknown`. El SDK viene del repositorio de VYRON, en GitHub. En Go, `vyron --new-go-extension mis-palabras`: mira [Una extensión en Go](extension-in-go.md).

## Construirla y comprobarla

```sh
vyron --build-extension mis-palabras
```

La extensión se lee como si VYRON la instalara: se muestran sus permisos y sus comandos, o el error, con su línea. En Rust y en Go, se construye antes, y su módulo se pone en su sitio, `extension.wasm`.

## Probarla

Escribe un archivo `nombres.txt`, y ejecuta el comando `capitals`, que recibe el texto del archivo, seleccionado entero:

```text nombres.txt
nora petit
ada king
```

```sh
vyron --try-extension mis-palabras capitals nombres.txt
```

```text
Nora Petit
Ada King
```

- **El archivo no cambia.** Para guardar la respuesta, añade `> otro.txt`. Los mensajes, el registro, los problemas encontrados y el panel salen aparte, por la salida de errores.
- Lo que guarda se borra al final, y nada sale hacia su servicio: esas dos cosas se prueban en VYRON.
- Recibe el idioma de tu sistema, y el proyecto es la carpeta en la que estás. Sin comando, VYRON muestra los que tiene.
- Los límites son los de VYRON, y un comando que falla da un código distinto de 0: un script o una CI puede probar tu extensión.

## Hacerla tuya

Cambia lo que dice `extension.toml`. El `id` debe ser solo tuyo, como `nora.palabras` aquí; y esta tiene un comando más, `order`:

```toml mis-palabras/extension.toml
id = "nora.palabras"
name = "Palabras"
version = "0.1.0"
author = "Nora Petit"
description = "Pone una mayúscula en cada palabra, y las líneas en orden."
api = "1.1"
main = "main.ry"
permissions = ["editor.read", "editor.write", "notify"]

[[commands]]
id = "capitals"
title = "Mayúscula en cada palabra"

[[commands]]
id = "order"
title = "Poner las líneas en orden"
```

`main.ry` responde a los dos. Un registro dice varias cosas a la vez, aquí un texto y un mensaje:

```rythme mis-palabras/main.ry
fn capitals(line) = words(line) |> map(capitalize) |> join(" ")

fn run(cx) = match cx.command
  "order" -> {
    replace: lines(cx.selection) |> sort |> join("\n")
    notify: "{len(lines(cx.selection))} líneas en orden"
  }
  _ -> lines(cx.selection) |> map(capitals) |> join("\n")
end
```

Compruébala otra vez, y prueba el nuevo comando:

```sh
vyron --build-extension mis-palabras
vyron --try-extension mis-palabras order nombres.txt
```

```text
message: 2 líneas en orden
ada king
nora petit
```

## Firmarla

```sh
vyron --new-extension-key ~/nora.key
vyron --sign-extension mis-palabras ~/nora.key
```

La clave se hace una sola vez: guarda una copia, y no la des nunca. La firma viene al final: después de un cambio, `--build-extension` dice que hay que rehacerla. [Firmar una extensión](sign-an-extension.md) dice por qué.

## Instalarla

En VYRON, *Extensiones*, luego *Instalar desde una carpeta…* y la carpeta `mis-palabras`. VYRON te pide que aceptes sus permisos, y sus comandos están en la paleta. Un `README.md` en la carpeta, si quieres, se muestra en su tarjeta.

## Ponerla en un catálogo

```sh
vyron --publish-extension mis-palabras mi-catalogo
```

Un catálogo es una carpeta: un índice, y los archivos de cada extensión. El comando la crea la primera vez, y luego le añade tus otras extensiones. Ponla tal cual en un sitio en `https://`. Da la dirección de la carpeta: pegada en *Extensiones*, bajo *En línea*, [añade tu catálogo](extensions.md#el-catálogo-de-otra-persona) junto al de VYRON, y se comprueba cada archivo antes de instalar. Para probarlo antes, `http://127.0.0.1:8000` también funciona.

- **Para una versión nueva**, cambia `version`, firma, y repite el comando: a quien tiene la extensión se le propone la actualización.
- **Una versión ya puesta no cambia más**, y solo tu clave da la siguiente: el comando rechaza lo demás.
- El catálogo que VYRON lee por sí mismo, en su propio sitio, acepta también las de otros autores, una vez comprobadas y aceptadas: [propón la tuya](propose-an-extension.md).
