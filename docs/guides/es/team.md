# Trabajar en equipo

[English](../en/team.md) · [Français](../fr/team.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Varias personas en un proyecto ya comparten su código, sus notas y sus reglas por [Git](git.md), y hablan de él en [las solicitudes de fusión](merge-requests.md). Un servidor tuyo añade lo que Git no lleva: quién está ahora, y las notas en el momento en que se escriben.

VYRON no lo necesita. Nadie más que tu equipo lo ejecuta, y nada va a él antes de que lo digas.

## Alguien ejecuta el servidor

`vyron-server` es un programa aparte, para un ordenador que se queda encendido.

```sh
vyron-server init nuestro-servidor "La tienda"
vyron-server serve nuestro-servidor
```

`init` muestra la primera invitación. El servidor solo responde a su propio ordenador mientras no tenga un certificado: [cómo abrirlo a un equipo](../../platform/server.md) (en francés).

## Unirse

*Herramientas › Equipo*, y luego la dirección del servidor, la invitación, tu nombre y el de este ordenador. No hay contraseña: tu ordenador guarda una clave en el llavero del sistema.

Crea después un equipo, e invita a los demás. Una invitación sirve una vez, durante una semana: envíala por un medio seguro.

| | Lee | Escribe | Decide quién está |
|---|---|---|---|
| Invitado | sí | no | no |
| Miembro | sí | sí | no |
| Propietario | sí | sí | sí |

## Compartir un proyecto

Ábrelo, y luego *Compartirlo con…* en la misma ventana. En los demás, *Abrir con…* lo propone solo cuando su proyecto tiene la misma dirección Git.

- **Quién está** se ve en la barra de estado.
- **El archivo que miras** solo se dice si lo marcas, y nunca el que guarda secretos.
- **Las notas** de *Project Memory* se reúnen en el momento en que se escriben. Cuando dos personas cambian la misma, los dos textos se quedan. También siguen en Git, para quien no usa el servidor.

*Dejar de compartir aquí* lo termina solo para ti.

## Los archivos que hizo el proyecto

Cuando el proyecto está compartido, la ventana *Equipo* muestra los archivos que guardaron [tus flujos](../../platform/workflow-engine.md). *Enviar al equipo* los pone en el servidor, con su commit y sus comandos; *Obtener* los pone entre tus versiones, comprobados. Nada sale ni llega solo.

## Las tareas

Una nota de *Project Memory* puede ser algo por hacer: marca *Por hacer* y di quién. El filtro *Por hacer* las reúne, *Está hecho* las cierra, y la primera página de la consola muestra las tuyas.

## Un ordenador que trabaja para el equipo

Un propietario añade un ejecutor en la ventana *Equipo*: un ordenador que lanza tus flujos en tu lugar. *Lanzar allí* le da el proyecto en el commit en que estás, si ya está enviado; sus pasos, lo que escriben y lo que hacen se leen en la misma ventana. Solo toma los proyectos que nombró su dueño, y nunca un despliegue: [ponerlo en marcha](../../platform/server.md#les-exécuteurs).

## Sin conexión

Todo sigue. VYRON lo vuelve a intentar solo: lo que escribiste sale entonces, y lo que te perdiste llega una vez.

## Desde un teléfono

*Abrir la consola*, abajo en la ventana *Equipo*, da una dirección y un código. En cualquier navegador ves los proyectos, quién está, y las notas; las respondes, y un propietario invita o quita a alguien. El código sirve una vez, durante cinco minutos. *Añadir a pantalla de inicio*, en el menú del navegador, la convierte en una aplicación del teléfono, sin pasar por una tienda.

Marca *Mi consola muestra lo que está en marcha aquí, y respondo*: la página *Tu trabajo* muestra entonces, solo a ti, tus agentes y tus flujos. Lees lo que piden y lo que cambian; rechazas, paras, o permites un comando una vez. Lo que podría perderse se decide en el ordenador. Quien lleva el servidor podría responder en tu lugar, dentro de estos límites: [los detalles](../../platform/server.md#votre-travail-de-loin).

## Un ordenador perdido, alguien que se va

*Tus ordenadores en este servidor* quita uno: se corta enseguida. Un propietario quita a alguien del equipo del mismo modo. Lo que esa persona escribió se queda.

## Aún no está

Varios cursores en el mismo archivo. Para eso, comparte una rama.
