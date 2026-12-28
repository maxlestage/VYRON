# Une extension qui parle à un service

[English](../en/extension-services.md) · **Français** · [Español](../es/extension-services.md) · [Tous les guides](../../../README.fr.md#guides)

Pour commencer : [Écrire une extension](write-an-extension.md).

Une extension n'a pas de réseau. Elle peut avoir une adresse, une seule, écrite dans son `extension.toml` : la personne la lit avant de l'installer, et rien d'autre ne peut être joint. Les demandes sont faites par VYRON, qui ajoute aussi la clé.

## Un exemple

Elle dit le titre du ticket dont le numéro est sélectionné. Son `extension.toml` demande la permission `service` et dit l'adresse dans `[service]` :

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

Et son `main.ry` :

```rythme
fn run(cx)
  number = trim(cx.selection)
  answer = cx.get("tickets/{number}")?
  if answer.status != 200 then return Err("No ticket {number}") else ()
  ticket = parse_json(answer.body)?
  {notify: "{number}: {ticket.title}"}
end
```

*Installer depuis un dossier* : VYRON montre l'adresse, puis demande la clé. Sélectionnez un numéro, puis lancez *Say the title of this ticket* depuis la palette.

## L'adresse

- `https://` seulement, avec le nom d'un serveur d'Internet. Un nombre (`192.168.1.1`), `localhost` ou un nom qui finit par `.local`, `.lan` ou `.internal` est refusé à l'installation. Un nom qui mène à cet ordinateur ou au réseau de la personne est refusé quand il est demandé.
- Ce que le programme demande est sous cette adresse : `tickets/12` est `https://tickets.example.com/api/tickets/12`. `..` ne remonte pas, et un signe qui n'est pas simple s'écrit comme `%20`.
- **Une redirection n'est pas suivie** : c'est une réponse, avec son état (301, 302).
- Une mise à jour qui change l'adresse, ou la façon d'envoyer la clé, est acceptée à nouveau avant d'être installée.

## La clé

`key`, facultatif, dit dans quel en-tête elle part, `{key}` étant sa place : `"X-Api-Key: {key}"`, par exemple. Sans `key`, rien n'est demandé.

- La personne la colle dans une fenêtre de VYRON. Elle va dans le trousseau du système, jamais dans un fichier ; sans trousseau, elle sert jusqu'à la fermeture de VYRON.
- **L'extension ne la voit jamais.** Quand le service la répète dans une réponse, VYRON met `•••` à sa place.
- Elle ne sert que pour cette adresse : avec une autre, VYRON l'oublie et en redemande une. *Clé de son service…*, dans la carte, la remplace ou l'oublie, et désinstaller l'extension l'oublie aussi.

## Ce que le programme peut faire

- `cx.get(chemin)` lit, `cx.post(chemin texte)` envoie un texte en JSON, et `cx.ask("DELETE" chemin)` ou `cx.ask("PUT" chemin texte)` fait le reste : `GET`, `HEAD`, `POST`, `PUT`, `PATCH` et `DELETE`.
- Chacun donne `Ok({status type body})`, quel que soit l'état, ou `Err(raison)` quand il n'y a pas eu de réponse. `parse_json(answer.body)` lit du JSON, et `to_json(valeur)` en écrit.
- Pour une commande : 20 demandes, 1 Mio envoyé dans chacune, 4 Mio répondus, 15 s pour une réponse et 30 s en tout. Cette attente ne compte pas dans les 3 s d'une commande.

## Ce qui peut partir, et ce qui ne peut pas

Ce que l'extension lit et ce qu'elle garde peut partir vers cette adresse : la fenêtre qui l'installe le dit.

- **Les fichiers qui gardent des secrets ne lui sont pas donnés** : `.env`, les clés, et ce qui est dans `.git`. Ni quand le programme les lit, ni quand l'un d'eux est ouvert : la commande ne se lance pas, et dit pourquoi.
- **Rien ne part quand elle se lance toute seule**, avec `on.open` ou `on.save` : seule une commande que la personne demande parle au service. [Un enchaînement](extension-checks.md) compte comme demandé, même celui que la personne laisse se lancer tout seul.
- Chaque demande est dans le journal de sa carte : la méthode, l'adresse et l'état. Ce qui suit `?` n'y est pas, car cela peut être ce que la personne a écrit.

Dans un enchaînement, une étape qui parle à un service est toujours refaite : la réponse a pu changer.

## En Rust, et dans un autre langage

`service::get`, `service::post` et `service::call(méthode, chemin, texte, type)` du SDK, avec `extension_for!("1.6", run)` :

```rust
match service::get("tickets/12") {
    Ok(answer) if answer.is_good() => Reply::notify(answer.body),
    Ok(answer) => Reply::notify(format!("Status {}", answer.status)),
    Err(why) => Reply::notify(why),
}
```

Un module écrit sans le SDK importe de `vyron` `service_call(ptr, len) -> i64`. Il donne un objet JSON (`method`, `path`, `body`, `type`), rien que des textes, et en lit un autre comme la réponse de `read_file` : `status`, `type` et `body`, ou `error`. −1 : sans la permission ; −2 : la demande est trop grosse.
