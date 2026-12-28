# Tu primera extensión

[English](../en/first-extension.md) · [Français](../fr/first-extension.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

De una carpeta vacía a una extensión instalada, con cinco comandos en un terminal. Lo que más puede hacer una extensión está en [Escribir una extensión](write-an-extension.md).

## Dónde está el comando

`vyron` es el propio programa de VYRON. Si el terminal no lo encuentra, da su ruta entera: en macOS, `/Applications/VYRON.app/Contents/MacOS/vyron`; en los demás, el archivo `vyron` (`vyron.exe`) de la carpeta donde lo pusiste.

En Windows, un programa con ventana no escribe nada en el símbolo del sistema. Añade `2>&1 | more` al final de cada comando para leer lo que dice.

## Crearla

```sh
vyron --new-extension mis-palabras
```

VYRON escribe dos archivos en una carpeta nueva, y nada si ya hay algo en ella. La extensión funciona tal cual:

- `extension.toml` dice lo que es, sus comandos y sus permisos. Cambia primero `id`, `name` y `author`: `id` debe ser solo tuyo, como `nora.palabras`.
- `main.ry` es su programa, en Rythme. No hay nada más que instalar.

Para empezar en Rust, `vyron --new-rust-extension mis-palabras`. Entonces necesitas [Rust](https://rustup.rs) 1.100 o posterior, y una vez `rustup target add wasm32-unknown-unknown`. El SDK viene del repositorio de VYRON, en GitHub. En Go, `vyron --new-go-extension mis-palabras`: mira [Una extensión en Go](extension-in-go.md).

## Construirla y comprobarla

```sh
vyron --build-extension mis-palabras
```

La extensión se lee como si VYRON la instalara: se muestran sus permisos y sus comandos, o el error, con su línea. En Rust y en Go, se construye antes, y su módulo se pone en su sitio, `extension.wasm`.

## Probarla

```sh
vyron --try-extension mis-palabras capitals nombres.txt
```

El comando `capitals` recibe el texto del archivo, seleccionado entero. El proyecto es la carpeta en la que estás.

- Se muestra su respuesta; **el archivo no cambia**. Para guardarla, añade `> otro.txt`.
- Sus mensajes, su registro, los problemas que encuentra y lo que muestra su panel salen aparte, por la salida de errores.
- Lo que guarda se borra al final, y nada sale hacia su servicio: esas dos cosas se prueban en VYRON.
- Recibe el idioma de tu sistema, como si la interfaz estuviera en él.
- Sin comando, VYRON muestra los que tiene. Sin archivo, no recibe ningún texto.

Los límites son los de VYRON, y un comando que falla da un código distinto de 0: un script o una CI puede probar tu extensión.

## Firmarla

```sh
vyron --new-extension-key ~/nora.key
vyron --sign-extension mis-palabras ~/nora.key
```

La clave se hace una sola vez, y la firma al final: después de un cambio, `--build-extension` dice que hay que rehacerla. [Firmar una extensión](sign-an-extension.md) dice por qué, y cómo guardar la clave.

## Instalarla

En VYRON, *Extensiones*, luego *Instalar desde una carpeta…* y la carpeta `mis-palabras`. VYRON te pide que aceptes sus permisos, y sus comandos están en la paleta. Para darla, da `extension.toml`, el programa (`main.ry` o `extension.wasm`), `extension.sig`, y un `README.md` si quieres: su tarjeta lo muestra.
