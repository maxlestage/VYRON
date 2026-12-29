# Proponer una extensión

[English](../en/propose-an-extension.md) · [Français](../fr/propose-an-extension.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

El catálogo que VYRON lee por sí mismo acepta las extensiones de otros autores. Un programa comprueba lo que propones, y luego el propietario de VYRON lo lee: nada entra sin su acuerdo.

Para dar la tuya sin esperar, [tu propio catálogo](first-extension.md#ponerla-en-un-catálogo) no necesita a nadie.

## Prepararla

1. [Escríbela](first-extension.md), y [fírmala](sign-an-extension.md) con tu clave.
2. Pon en una sola carpeta, con el nombre de su identificador (`nora.palabras`), lo que recibe todo el mundo, y nada más: `extension.toml`, lo que ejecuta, `README.md`, `LICENSE` y `extension.sig`.
3. Compruébala como lo hará el catálogo:

```sh
vyron --check-extension nora.palabras
```

El comando dice lo que hay que corregir, y luego lo que mirará la persona que la acepte. Firma al final: cualquier cambio posterior se nota.

## Lo que la deja fuera

- **Un nombre que no es tuyo**: `vyron.`, la palabra VYRON, o el nombre de una extensión que ya está.
- **Sin firma, sin licencia, o sin un README.md** que diga lo que hace.
- **Un archivo que no forma parte de ella**: una clave, una nota, una carpeta.
- **Un carácter que nadie ve** y que cambia la lectura de un texto.
- **Un comando que falla**, no termina nunca o toma demasiada memoria, con un texto pequeño.
- **Un módulo sin su fuente**: `README.md` da una dirección `https://` donde leerla y volver a construirla.
- **Una versión ya publicada con otros archivos**, más antigua, o firmada con otra clave.

## Proponerla

Añade la carpeta en `extensions/community/` del [repositorio de VYRON](https://github.com/maxlestage/VYRON), con una solicitud de fusión. Las comprobaciones se lanzan solas allí. El propietario lee después lo que puede hacer, su fuente, y su servicio si tiene uno; acepta, o dice por qué no.

Una vez aceptada, entra en el catálogo en su próxima firma. Una versión nueva sigue el mismo camino, con la misma clave.

## Después

Una extensión que resulta mala se retira del catálogo, con una razón que leen quienes la tienen. Dilo en cuanto lo sepas, con una solicitud de fusión sobre `extensions/withdrawn.toml`.
