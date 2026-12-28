# Une extension en Go

[English](../en/extension-in-go.md) · **Français** · [Español](../es/extension-in-go.md) · [Tous les guides](../../../README.fr.md#guides)

Go construit des extensions comme Rust, avec les mêmes permissions, les mêmes limites et les mêmes panneaux. Pour commencer : [Votre première extension](first-extension.md).

## La créer

```sh
vyron --new-go-extension mes-mots
vyron --build-extension mes-mots
vyron --try-extension mes-mots upper noms.txt
```

Il vous faut [Go](https://go.dev/dl/) ; la première construction télécharge le SDK depuis le dépôt de VYRON et l'écrit dans `go.mod`. `extension.toml` dit `api = "1.8"` : un VYRON plus ancien dira qu'il faut le mettre à jour.

## Le programme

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

`vyron.Extension` est appelée dans `init` : VYRON n'exécute jamais `main`. Chaque commande part d'un programme neuf ; pour retrouver une valeur, il faut la garder.

## Ce que le SDK donne

- `Replace`, `Notify` et `AndNotify` : la réponse.
- `ReadFile` : un fichier du projet, avec `project.read`.
- `Everywhere.Keep`, `Kept`, `Forget` et `Names`, ou `Project.…` pour le projet ouvert, avec `storage`.
- `Panel{…}.Show`, `Held` et `Pressed` : [un panneau](extension-panels.md), avec `panel`.
- `Problem` et `ProblemIn` : [ce qu'elle trouve](extension-checks.md).
- `Get`, `Post` et `Call` : [son service](extension-services.md), avec `service`.
- `Log`, ou `fmt.Println` : son journal.

Hors de VYRON, `go test` lance vos tests comme d'habitude : ce que vous gardez reste en mémoire, et il n'y a ni projet ni service.

## Un système vide

Go construit ses programmes pour un système. Celui que VYRON leur donne n'a rien :

- **aucun fichier**, aucun dossier, aucune variable, aucun argument, aucun réseau : `os.ReadFile` et `net.Dial` répondent une erreur. Le projet passe par `ReadFile`, le service par `Get` ;
- **l'heure ne passe pas** : `time.Now` est en 1970, et `time.Sleep` rend la main tout de suite. Une limite de temps écrite en Go ne sert donc à rien : c'est VYRON qui arrête une commande trop longue ;
- **le hasard est vrai** : `crypto/rand` vient de votre ordinateur. Go s'en sert même quand vous ne le demandez pas : un enchaînement refait donc à chaque fois une étape faite par une extension en Go.

Un `panic` arrête la commande : sa première ligne est montrée, le reste est dans le journal.

## Sa taille

Un programme en Go apporte son moteur : environ 2 Mio, et 4 Mio avec `fmt` et JSON, contre 30 Kio en Rust. La première commande attend que VYRON prépare le module ; les suivantes partent aussitôt.
