# Una extensión que habla con un servicio

[English](../en/extension-services.md) · [Français](../fr/extension-services.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Para empezar: [Escribir una extensión](write-an-extension.md).

Una extensión no tiene red. Puede tener una dirección, una sola, escrita en su `extension.toml`: la persona la lee antes de instalarla, y no se puede llegar a nada más. Las peticiones las hace VYRON, que también añade la clave.

## Un ejemplo

Dice el título del ticket cuyo número está seleccionado. Su `extension.toml` pide el permiso `service` y dice la dirección en `[service]`:

```toml
id = "nora.tickets"
name = "Tickets"
version = "1.0.0"
author = "Nora Petit"
api = "1.6"
main = "main.ry"
permissions = ["editor.read", "notify", "service"]

[service]
address = "https://tickets.example.com/api/"
key = "Authorization: Bearer {key}"

[[commands]]
id = "title"
title = "Say the title of this ticket"
```

Y su `main.ry`:

```rythme
fn run(cx)
  number = trim(cx.selection)
  answer = cx.get("tickets/{number}")?
  if answer.status != 200 then return Err("No ticket {number}") else ()
  ticket = parse_json(answer.body)?
  {notify: "{number}: {ticket.title}"}
end
```

*Instalar desde una carpeta*: VYRON muestra la dirección y después pide la clave. Selecciona un número y ejecuta *Say the title of this ticket* desde la paleta.

## La dirección

- Solo `https://`, con el nombre de un servidor de Internet. Un número (`192.168.1.1`), `localhost` o un nombre que acaba en `.local`, `.lan` o `.internal` se rechaza al instalar. Un nombre que lleva a este ordenador o a la red de la persona se rechaza cuando se pide.
- Lo que pide el programa está bajo esa dirección: `tickets/12` es `https://tickets.example.com/api/tickets/12`. `..` no sube, y un signo que no es simple se escribe como `%20`.
- **No se sigue una redirección**: es una respuesta, con su estado (301, 302).
- Una actualización que cambia la dirección, o la forma de enviar la clave, se acepta de nuevo antes de instalarse.

## La clave

`key`, opcional, dice en qué cabecera sale, y `{key}` es su sitio: `"X-Api-Key: {key}"`, por ejemplo. Sin `key`, no se pide nada.

- La persona la pega en una ventana de VYRON. Va al llavero del sistema, nunca a un archivo; sin llavero, sirve hasta que se cierre VYRON.
- **La extensión no la ve nunca.** Cuando el servicio la repite en una respuesta, VYRON pone `•••` en su lugar.
- Solo sirve para esa dirección: con otra, VYRON la olvida y pide una nueva. *Clave de su servicio…*, en la tarjeta, la sustituye o la olvida, y desinstalar la extensión también la olvida.

## Lo que puede hacer el programa

- `cx.get(ruta)` lee, `cx.post(ruta texto)` envía un texto en JSON, y `cx.ask("DELETE" ruta)` o `cx.ask("PUT" ruta texto)` hace el resto: `GET`, `HEAD`, `POST`, `PUT`, `PATCH` y `DELETE`.
- Cada uno da `Ok({status type body})`, sea cual sea el estado, o `Err(razón)` cuando no hubo respuesta. `parse_json(answer.body)` lee JSON, y `to_json(valor)` lo escribe.
- Para un comando: 20 peticiones, 1 MiB enviado en cada una, 4 MiB respondidos, 15 s por respuesta y 30 s en total. Esa espera no cuenta en los 3 s de un comando.

## Lo que puede salir y lo que no

Lo que la extensión lee y lo que guarda puede salir hacia esa dirección: la ventana que la instala lo dice.

- **No se le dan los archivos que guardan secretos**: `.env`, las claves y lo que hay en `.git`. Ni cuando el programa los lee, ni cuando uno está abierto: entonces el comando no se ejecuta y dice por qué.
- **Nada sale cuando se ejecuta sola**, con `on.open` u `on.save`: solo un comando que pide la persona habla con el servicio. [Un flujo](extension-checks.md) cuenta como pedido, incluso el que la persona deja que empiece solo.
- Cada petición está en el registro de su tarjeta: el método, la dirección y el estado. Lo que sigue a `?` no está, porque puede ser lo que escribió la persona.

En un flujo, un paso que habla con un servicio siempre se repite: la respuesta pudo cambiar.

## En Rust y en otro lenguaje

`service::get`, `service::post` y `service::call(método, ruta, texto, tipo)` del SDK, con `extension_for!("1.6", run)`:

```rust
match service::get("tickets/12") {
    Ok(answer) if answer.is_good() => Reply::notify(answer.body),
    Ok(answer) => Reply::notify(format!("Status {}", answer.status)),
    Err(why) => Reply::notify(why),
}
```

Un módulo escrito sin el SDK importa de `vyron` `service_call(ptr, len) -> i64`. Da un objeto JSON (`method`, `path`, `body`, `type`), todo textos, y lee otro como la respuesta de `read_file`: `status`, `type` y `body`, o `error`. −1: sin el permiso; −2: la petición es demasiado grande.
