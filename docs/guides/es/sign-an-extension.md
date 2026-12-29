# Firmar una extensión

[English](../en/sign-an-extension.md) · [Français](../fr/sign-an-extension.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Para empezar: [Escribir una extensión](write-an-extension.md).

Firmar una extensión permite a VYRON reconocer lo que viene después. Cuando alguien ha instalado una versión firmada con tu clave, solo tu clave puede actualizarla: nadie más puede dar la suya con el mismo nombre.

## Tu clave, una sola vez

```sh
vyron --new-extension-key ~/nora.key
```

VYRON escribe la clave en este archivo, que solo tú puedes leer en Linux y macOS, y muestra cinco grupos de cuatro signos, como `7C1E 09AB 52F0 D3E8 4B66`. Publica estos signos junto a tu extensión: es lo que los demás compararán.

- **No des nunca el archivo**, ni lo pongas en un repositorio. Quien lo tiene puede firmar en tu lugar. VYRON se niega a escribirlo en la carpeta de una extensión, o sobre un archivo que existe.
- **Guarda una copia.** VYRON no puede rehacerla. Sin ella, empiezas de nuevo con otra clave, y cada persona tiene que desinstalar la extensión antes de tomar lo que viene después.

## Firmar

```sh
vyron --sign-extension mi-extension ~/nora.key
```

VYRON lee la extensión como si la instalara, y escribe `extension.sig` junto a `extension.toml`. Da este archivo con los demás. Hazlo al final: un signo cambiado después, y la extensión se rechaza.

## Ponerla en un catálogo

```sh
vyron --publish-extension mi-extension mi-catalogo
```

La carpeta `mi-catalogo` se pone tal cual en un sitio web: se añade en VYRON [por su dirección](extensions.md#el-catálogo-de-otra-persona). Una versión publicada ya no cambia, y la siguiente pide la misma clave. De la carpeta vacía al catálogo: [Tu primera extensión](first-extension.md).

¿Has encontrado un defecto y la siguiente no está lista? Retírala, con el motivo:

```sh
vyron --withdraw-extension nora.lista mi-catalogo "Olvida la última línea."
```

Quien tiene esta versión, o una anterior, lo lee en VYRON; una versión siguiente se publica como siempre.

## Lo que ve quien la instala

- **La primera vez**, la ventana dice *Firmada con la clave…*, con los signos que hay que comparar. VYRON no sabe quién eres: el nombre del autor es el que la extensión se da, solo la clave es segura.
- **Sin firma**, dice *Sin firma*, y que nada dice quién la hizo. Se puede instalar de todos modos.
- **Una actualización firmada con la misma clave** se instala sin otra pregunta, salvo si pide un derecho más.
- **Una actualización firmada con otra clave, o que ya no lo está, se rechaza**, y nada cambia. Para tomarla de todos modos, primero hay que desinstalar la que está, con lo que guarda.
- **Un archivo cambiado desde la firma** también hace que se rechace, incluso en una primera instalación.

Lo que viene con VYRON, o de su catálogo en línea, está firmado por VYRON: su tarjeta dice *Proporcionada por VYRON*, y nada más puede ocupar su lugar.

## Lo que no dice

- Una firma dice de quién viene una extensión, no que sea buena: sus permisos y la caja de arena la limitan igual.
- Una versión antigua firmada con la misma clave puede reemplazar a una más reciente, desde una carpeta.
- Una extensión instalada sin firma puede ser reemplazada por cualquier otra del mismo nombre; si esa está firmada, su clave se muestra antes.

## El archivo

`extension.sig` es un texto TOML, con `format = 1`, la clave pública `key` y la firma `signature` (Ed25519, en base64). Lo que se firma es la línea `VYRON extension`, luego una línea por cada archivo, su SHA-256 en hexadecimal, un espacio y su nombre: `extension.toml`, el código (`extension.wasm` o `main.ry`) y `README.md` si lo hay. Otra herramienta puede, por tanto, hacerla o comprobarla.
