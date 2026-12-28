# An extension that talks to a service

**English** · [Français](../fr/extension-services.md) · [Español](../es/extension-services.md) · [All guides](../../../README.md#guides)

To begin: [Write an extension](write-an-extension.md).

An extension has no network. It can have one address, a single one, written in its `extension.toml`: the person reads it before installing, and nothing else can be reached. The requests are made by VYRON, which also adds the key.

## An example

It says the title of the ticket whose number is selected. Its `extension.toml` asks for the permission `service` and says the address in `[service]`:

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

And its `main.ry`:

```rythme
fn run(cx)
  number = trim(cx.selection)
  answer = cx.get("tickets/{number}")?
  if answer.status != 200 then return Err("No ticket {number}") else ()
  ticket = parse_json(answer.body)?
  {notify: "{number}: {ticket.title}"}
end
```

*Install from a folder*: VYRON shows the address, then asks for the key. Select a number, then run *Say the title of this ticket* from the palette.

## The address

- `https://` only, with the name of a server of the Internet. A number (`192.168.1.1`), `localhost` or a name ending in `.local`, `.lan` or `.internal` is refused at install. A name that leads to this computer or to the network of the person is refused when it is asked.
- What the program asks for is under this address: `tickets/12` is `https://tickets.example.com/api/tickets/12`. `..` does not go back up, and a sign that is not plain is written like `%20`.
- **A redirect is not followed**: it is an answer, with its status (301, 302).
- An update that changes the address, or how the key is sent, is agreed to again before it is installed.

## The key

`key`, optional, says in which header it goes, `{key}` being its place: `"X-Api-Key: {key}"`, for example. Without `key`, nothing is asked for.

- The person pastes it in a window of VYRON. It goes to the keychain of the system, never in a file; without a keychain, it serves until VYRON closes.
- **The extension never sees it.** When the service repeats it in an answer, VYRON puts `•••` in its place.
- It serves for this address only: with another, VYRON forgets it and asks for one again. *Key of its service…*, in the card, replaces or forgets it, and uninstalling the extension forgets it too.

## What the program can do

- `cx.get(path)` reads, `cx.post(path text)` sends a text in JSON, and `cx.ask("DELETE" path)` or `cx.ask("PUT" path text)` does the rest: `GET`, `HEAD`, `POST`, `PUT`, `PATCH` and `DELETE`.
- Each gives `Ok({status type body})`, whatever the status, or `Err(reason)` when there was no answer. `parse_json(answer.body)` reads JSON, and `to_json(value)` writes it.
- For a command: 20 requests, 1 MiB sent in each, 4 MiB answered, 15 s for an answer and 30 s in all. This wait does not count in the 3 s of a command.

## What may leave, and what may not

What the extension reads and what it keeps may go to this address: the window that installs it says so.

- **The files that keep secrets are not given to it**: `.env`, the keys, and what is in `.git`. Neither when the program reads them, nor when one is open: the command then does not run, and says why.
- **Nothing leaves when it runs by itself**, with `on.open` or `on.save`: only a command that the person asks for talks to the service. [A workflow](extension-checks.md) counts as asked for, even one that the person lets start by itself.
- Each request is in the log of its card: the method, the address and the status. What follows `?` is left out, since it may be what the person wrote.

In a workflow, a step that talks to a service is always done again: its answer may have changed.

## In Rust, and in another language

`service::get`, `service::post` and `service::call(method, path, text, type)` of the SDK, with `extension_for!("1.6", run)`:

```rust
match service::get("tickets/12") {
    Ok(answer) if answer.is_good() => Reply::notify(answer.body),
    Ok(answer) => Reply::notify(format!("Status {}", answer.status)),
    Err(why) => Reply::notify(why),
}
```

A module written without the SDK imports from `vyron` `service_call(ptr, len) -> i64`. It gives a JSON object (`method`, `path`, `body`, `type`), all texts, and reads like the answer of `read_file` another one: `status`, `type` and `body`, or `error`. −1: without the permission; −2: the request is too large.
