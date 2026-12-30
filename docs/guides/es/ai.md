# Trabajar con la IA

[English](../en/ai.md) · [Français](../fr/ai.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

No se envía nada hasta que lo pides, y tú eliges adónde.

## Elegir un modelo

El elemento IA de la barra de estado (o la pantalla de bienvenida) elige el proveedor:

- **gratis y sin clave** para empezar (Pollinations);
- **en tu ordenador**: Ollama o LM Studio, nada sale de él; los modelos de Ollama se descargan desde el mismo menú;
- **una veintena de proveedores** (OpenRouter, Groq, Gemini, Mistral, Anthropic, OpenAI, DeepSeek…) o cualquier servidor compatible con OpenAI.

Una clave pegada en los ajustes se guarda en el llavero del sistema, nunca en el archivo de ajustes. *Guardar y probar* la comprueba. Nunca viaja en claro (`http://`) hacia otro ordenador: solo por `https`, o hacia un modelo de tu máquina.

## Tus secretos

Las contraseñas, claves y tokens que VYRON reconoce van ocultos en todo lo que VYRON envía a un modelo, y vuelven a su sitio en un cambio, una traducción o una sugerencia de código. Un secreto que VYRON no reconoce iría tal cual: revisa lo que envías. Un archivo privado (`.env`, una clave) solo va a un proveedor en línea si lo aceptas, y en él no hay sugerencias.

## Preguntar

- `Ctrl+L` abre el asistente. La selección, o el archivo y la línea del cursor, acompaña la pregunta. También van las funciones y los tipos que tus líneas usan en el resto del proyecto. *Enviado a la IA con tu pregunta*, debajo de la respuesta, dice todo lo que se envió.
- `@` nombra un archivo, `@selection`, `@problems`, `@diff`, `@terminal`, o lo que saben las herramientas del proyecto: `@hotspots`, `@expertos`, `@tests`, `@historial`…
- Las reglas del proyecto (`AGENTS.md`, `.vyron/rules.md`, `.cursorrules`…) acompañan cada pregunta.
- Si una respuesta cita un archivo que no está en el proyecto, o una línea más allá de su final (`src/shop.py:90`), VYRON lo dice debajo de la respuesta. Una función o un dato inventado no se detecta: compruébalo.

## Cambiar el código

- `Ctrl+Mayús+I` (*Editar con el asistente*): di qué cambiar; el cambio se muestra línea a línea, `Ctrl+Intro` lo acepta, `Esc` lo rechaza. La IA también recibe las funciones y los tipos que tus líneas usan en otras partes del proyecto, los problemas señalados en ellas y las notas del equipo sobre el archivo. *Fragmentos enviados a la IA* da la lista.
- El ✦ delante de un problema en *Problemas* lo corrige con la IA.
- Un clic derecho: explicar, documentar, escribir tests, hacer más rápido o más simple, traducir a otro lenguaje.
- *AI Review* revisa tus cambios, y el ✦ del panel de Git escribe el mensaje del commit. Si hay demasiados para un solo envío, los archivos que escribes pasan antes que los de una herramienta (`Cargo.lock`). *Archivos enviados enteros a la IA* dice, archivo por archivo, qué se ha enviado y qué no ha leído la IA. De un archivo privado solo se envía el nombre.
- En las herramientas (Decoder, Security Scanner, estudios, terminal, traducción…), *Ver el texto enviado a la IA*, bajo la respuesta, muestra lo que salió, con los secretos reconocidos sustituidos por puntos.
- *Activar o desactivar las sugerencias de la IA* propone lo que sigue, en gris; `Tab` lo toma. La IA recibe el texto alrededor del cursor y las funciones del proyecto que usan esas líneas. Pasa el ratón por la marca *Tab* tras la sugerencia para ver qué se ha enviado.

## Dejar trabajar al agente

El interruptor *Agente* junto a la pregunta le da una tarea. Lee, busca y edita el proyecto, solo ejecuta un comando si lo permites, prueba una corrección con los tests antes y después, y lista cada archivo cambiado: consérvalos o deshazlos. Con *Revisar antes*, no escribe nada hasta que aceptas cada parte.

Antes de empezar, *Misión* debajo de la pregunta dice hasta dónde llega: el objetivo, el nivel, las carpetas, lo que puede usar y sus límites. Ajustas esos límites ahí mismo: pasos, tiempo, tokens, archivos modificados, comandos y tests. Al llegar a uno, se detiene y te pregunta: *Continuar* le da otro tanto, *Terminar aquí* conserva lo hecho. El tiempo que tardas en responder no cuenta.

El nivel dice lo que el agente puede hacer, y VYRON lo detiene si intenta más. En el nivel 1, aconseja: no cambia ningún archivo y no ejecuta nada. En el nivel 2, propone, y aceptas cada cambio. En el nivel 3, actúa, y aún te pregunta antes de un comando, un archivo privado o un archivo que ejecuta código. En el nivel 4, en Linux y macOS, trabaja solo en una copia: sus comandos empiezan sin pregunta, detrás de [un muro](../../security/sandboxing.md) que los mantiene ahí. Internet aún se te pregunta, y lo revisas todo al final.

Al final, VYRON dice lo que está probado, por lo que ha visto él mismo y no por las palabras del agente. *Terminado · probado por los tests* solo aparece si los tests pasaron después del último cambio. Si no, dice *sin probar*, y por qué: ningún test, tests demasiado antiguos o parados antes del final. La ficha dice también si se ha añadido un secreto, qué archivos leer primero, lo que nadie ha comprobado, y los archivos que suelen cambiar con estos y han quedado igual.

El rol dice a quién confías la misión. *General* hace lo que pides. *Revisión* lee lo que has cambiado y dice qué puede fallar, sin modificar ni ejecutar nada: VYRON comprueba que lo ha leído todo y que los lugares citados existen. *Seguridad* responde a cada alerta de Security Scanner, también sin modificar nada; VYRON nombra las que se quedan sin respuesta. *Arquitectura* dice cómo hacer un cambio, archivo por archivo.

*Desarrollo* cambia el código y escribe los tests que lo acompañan: sin un test nuevo que haya pasado, el trabajo se muestra como *sin probar*. *Depuración* busca por qué algo falla y lo corrige: VYRON recuerda los tests que ha visto fallar y luego pasar una vez cambiado el código. *Tests* escribe tests y nada más, en una copia; si cambia otro archivo, no se recupera, y VYRON cuenta los tests nuevos que ve pasar.

*Rendimiento* hace algo más rápido: VYRON mide el mismo comando cinco veces antes y cinco después, y solo dice *más rápido* si la diferencia es clara. *Documentación* escribe documentos y nada más; VYRON comprueba que los archivos citados y los enlaces existen. *Versión* prepara la próxima versión, su número y sus novedades, y nunca la publica. Estos dos últimos no ejecutan nada, y tú revisas antes de que se escriba nada.

Una misión puede pasar de un agente a otro. *→ +*, junto al rol, añade el que continúa; *Equipo recomendado* elige según tu petición: *Depuración* y *Revisión* para un error, por ejemplo. Cada uno parte de lo que entregaron los anteriores y se limita a su trabajo. El que revisa puede devolver el trabajo una vez; si al final aún pide una corrección, VYRON lo dice. Todo ocurre en una copia, con un solo presupuesto, y no se escribe nada en tu proyecto sin tu acuerdo.

*En el proyecto* o *En una copia*, en el nivel 3: en una copia, el agente cambia los archivos y ejecuta las pruebas aparte, y tu proyecto solo cambia con lo que aceptas al final. La copia no tiene archivos privados ni lo que Git ignora: si las pruebas necesitan paquetes, el agente te pide instalarlos allí. Lo que no se recupera se nombra. VYRON guarda esta elección.

*Dárselo a otro agente, al mismo tiempo*, junto al botón de parar, da lo que acabas de escribir a un segundo agente. El botón «+» también deja que el agente siga al lado. Una lista en lo alto del asistente dice entonces quién trabaja, quién espera y qué está listo para revisar. Dos agentes nunca cambian el mismo archivo a la vez: el segundo espera a que aceptes o rechaces los cambios del primero, y sigue desde ahí.

*Probar otra solución*, bajo unos cambios propuestos, da la misma petición al agente o al modelo elegido, sin enseñarle la primera respuesta. VYRON muestra entonces las dos lado a lado: archivos, líneas, tiempo, coste. *Lanzar los tests en las dos* prueba cada una en su copia del proyecto y nombra los tests que una rompe. Te quedas con una; la otra se rechaza. Lo que Git ignora, como las dependencias instaladas, falta en estas copias. El botón no aparece cuando el agente de VYRON ya ha escrito en el proyecto.

En Linux y macOS, un muro del sistema mantiene los comandos en la copia: no leen tus otros archivos ni tus claves, y solo tienen Internet si la pregunta lo dice y tú aceptas. En los demás sistemas, un comando que permites puede actuar fuera de la copia; la ficha de la misión lo dice. Con el [contenedor del proyecto](dev-container.md), los comandos se ejecutan en un contenedor hecho para la copia.

*Dónde puede cambiar archivos* limita la misión a algunas carpetas del proyecto: en lo demás, el agente lee sin cambiar nada. VYRON guarda esta elección para cada proyecto. Un comando que permites puede cambiar otros archivos de todos modos.

El tiempo y los tokens se comprueban entre dos pasos: un comando largo puede pasarse un poco. Cuando el proveedor no dice cuántos tokens ha contado, VYRON los estima. Un archivo cambiado por un comando no entra en la cuenta de archivos. Detener la misión también detiene el comando en curso y lo que ha lanzado. Un agente externo tiene sus propios límites.

La conversación de cada proyecto vuelve en el próximo inicio. Si VYRON se cerró, aunque fuera de golpe, durante una misión, te la muestra con lo que estaba hecho: *Reanudar* sigue desde ahí, *Abandonar* la termina. El agente vuelve entonces a leer los archivos; un cambio solo propuesto, aún no aceptado, se pierde.

Una conversación se queda en tu ordenador, 90 días como máximo sin volver a abrirse. VYRON oculta en ella los secretos que reconoce, y no pone el texto de los archivos ni una respuesta que sigue a la lectura de un archivo privado. *Nueva conversación* borra la anterior del disco. Para no guardarlas: *Ajustes › Guardar las conversaciones*. Con dos ventanas en el mismo proyecto, solo la primera guarda la suya.

El agente recibe igual, con su tarea, lo que usa la selección, y la misma lista está debajo de su trabajo. Con un agente externo, dice lo que VYRON le dio; lo que lee después en la copia no aparece.

También pregunta antes de tocar un archivo cuyo contenido se ejecutará: un script, un archivo de compilación y los de la integración continua (GitHub Actions, GitLab CI, Forgejo, Gitea, Jenkins y los demás). En una carpeta que no has aprobado, lee y cambia archivos pero no ejecuta nada; si abres otra carpeta mientras trabaja, tampoco ejecuta nada más.

Antes de cambiar o eliminar un archivo, VYRON guarda una copia en tu ordenador, 30 días como máximo y hasta 1 GB en total. *Archivos tocados por el agente: recuperarlos* (menú *Archivo* o paleta) los muestra, incluso después de cerrar VYRON: restaura un archivo, míralo o guárdalo en otro lugar, y elimina las copias cuando quieras. No salen de tu ordenador, pero no están cifradas, tampoco las de los archivos privados.

*Diario de la IA* (menú *Archivo* o *Comprender*, o paleta) guarda lo que hicieron los agentes, tarea por tarea: tu petición, los archivos enviados, cada comando, cada pregunta con tu respuesta, y lo que aceptaste o rechazaste. Se queda en tu ordenador, sin límite de tiempo, aunque no guardes las conversaciones, y solo tú puedes borrarlo. Una línea cambiada después se nota: la ventana da su número. El contenido de los archivos y las respuestas de la IA no están; los secretos reconocidos se ocultan.

Antes de un comando, VYRON copia del mismo modo los archivos del proyecto que Git no podría devolver, y nombra los que no copia: dependencias, carpetas de compilación, archivos demasiado grandes. Cuando no puede guardar una copia, te pregunta antes de seguir. No está cubierto:

- un comando que elimina `.git`, reescribe ramas o actúa fuera del proyecto;
- un archivo creado mientras se ejecuta un comando;
- lo que un agente externo escribe por su cuenta en el proyecto: trabaja en una copia, pero tiene los mismos permisos que tú.

Lee entonces cada comando antes de permitirlo.

Los comandos y los tests que ejecuta el agente no reciben las contraseñas, claves y tokens que guardan tus variables de entorno (`PASSWORD`, `API_KEY`, `GITHUB_TOKEN`…), y sus valores, a partir de 8 caracteres, van ocultos en lo que lee el modelo. Un test que necesita una clave falla entonces con el agente: ejecútalo tú en *Test Radar*.

Un comando del agente espera su turno, cinco minutos como mucho: si *Test Radar*, *Performance Observatory* o *Build Flow* ya trabaja en el proyecto, el panel dice qué espera y luego empieza. Lo que ejecutas tú empieza siempre enseguida. VYRON no ve lo que se ejecuta en un terminal, en un agente externo o en otro VYRON.

VYRON reconoce estas variables por su nombre: una contraseña con otro nombre, o en una dirección como `DATABASE_URL`, se pasa al comando. Esto evita una fuga por accidente, no un programa malicioso: lo que se ejecuta tiene los mismos permisos que tú.

## Dar herramientas al agente (MCP)

Un servidor de herramientas es un programa instalado en tu ordenador que da al agente lo que VYRON no tiene: tus incidencias, tu base de datos, tu navegador… Habla el protocolo MCP, y sus instrucciones dicen cómo iniciarlo.

1. En *Preferencias*, *Asistente*, *Servidores de herramientas (MCP)*, elige *Añadir un servidor…*: un nombre, su programa y sus argumentos, uno por línea. Si sus instrucciones dan un bloque JSON, pégalo en lugar del programa: rellena el resto.
2. Si necesita una clave, ponla en una variable de tu ordenador y escribe el nombre de esa variable en *Avanzado*, nunca su valor.
3. *Comprobar* lo inicia un momento en una carpeta vacía y muestra sus herramientas, sin usar ninguna.

**Un servicio en línea** da a veces una dirección en lugar de un programa: pégala en el mismo sitio (`https://…`), con el nombre de la variable que contiene su clave. VYRON solo envía esta clave a esta dirección. Lo que el agente da a sus herramientas sale hacia ese servicio, después de tu permiso. Un servicio en el que hay que iniciar sesión con el navegador aún no es compatible.

El servidor se inicia con una misión que puede actuar, en una carpeta de confianza, y se detiene con ella. Antes de cada herramienta, el agente te pide permiso y muestra lo que le da; *Siempre* vale para esa herramienta, durante la misión. VYRON no sabe qué hace una herramienta: tiene tus permisos, puede actuar fuera del proyecto, y entonces nada se puede deshacer. Un proyecto no puede añadir servidores. Los agentes externos solo reciben los que marcas para ellos.

## Trabajar con un agente externo

Un agente externo es un programa de tu ordenador que sabe trabajar con un editor (protocolo ACP). VYRON no elige ninguno por ti. *Ver la lista pública…*, en el mismo sitio, [instala uno tras tu permiso](../../ai/external-agents.md#la-liste-publique).

1. En *Preferencias*, *Asistente*, *Agentes externos*, elige *Añadir un agente…*. Dale un nombre y escribe el nombre de su programa: VYRON lo busca y muestra dónde lo ha encontrado. Si encuentra OpenCode o Gemini CLI, [ambos probados](../../ai/external-agents.md), propone rellenar el formulario. Su documentación dice qué argumentos necesita el protocolo ACP; escribe uno por línea. Un proyecto no puede añadir ni cambiar ninguno.
2. Haz clic en *Comprobar*. VYRON inicia el agente un momento en una carpeta vacía, sin tu proyecto, y dice qué falla: programa no encontrado, argumento olvidado, sesión sin iniciar. Si el agente necesita que inicies sesión, elige cómo.
3. Elige el modo en el que pregunta antes de actuar, según sus propias descripciones, y luego *Guardar*.
4. En el asistente, activa *Agente* y elígelo encima de tu pregunta.
5. La primera vez que lo inicies, lee lo que te dice VYRON antes de aceptar.

Que la comprobación salga bien no dice que tu cuenta o tu clave sean correctas: lo verás en tu primera petición. VYRON no guarda ninguna clave de un agente. Si el tuyo lee una clave de una variable, añade el nombre de esa variable en *Avanzado*. Si el agente rechaza tu cuenta más tarde, *Comprobar* también permite iniciar sesión de nuevo. Si VYRON, abierto desde el Dock o el menú, no ve la variable, ábrelo desde tu terminal.

Trabaja en una copia del proyecto. La copia protege tu proyecto, donde VYRON solo escribe lo que aceptas, pero no el resto de tu ordenador, donde el agente puede leer, cambiar o borrar archivos y usar Internet, como cualquier programa que inicias.

El agente te pide permiso según sus propios ajustes: si VYRON no sabe en qué modo pregunta, te propone los del agente. Para cambiar un archivo de la copia, no tiene que preguntarte: al final revisas cada cambio y eliges lo que escribe VYRON. Si el agente se detiene a la mitad, lo que había hecho se te propone igualmente.

VYRON también le presta lo que entiende del proyecto: su salud, sus últimas pruebas, las notas del equipo, el historial, quién conoce cada archivo, qué usa una función. El agente lo pide cuando lo necesita; solo puede leer, y los secretos se ocultan. Como tus archivos, lo que pide va al servicio que utiliza, y la lista de lo que recibe no lo muestra. Para no prestar nada, desmarca *Prestarle lo que VYRON entiende del proyecto* en sus ajustes.

Si aun así el agente escribe en la carpeta original, VYRON no lo impide, pero al final te señala los archivos que cambiaron sin revisión. No te señala los que Git ignora o tus ajustes excluyen.

Lo que aceptas se escribe o se borra en tu proyecto una vez guardada una copia de lo que reemplaza, y puedes deshacerlo. Más tarde, incluso después de cerrar VYRON, *Archivos tocados por el agente: recuperarlos* te lo devuelve. Si no se puede guardar ninguna copia, no se escribe nada sin tu permiso. Un archivo que pusiste en solo lectura se queda como está: ni el agente ni lo que aceptas de él lo reemplaza.

## Comparar

*IA: comparar modelos* envía una misma petición a cuatro modelos como mucho y muestra lado a lado sus respuestas, su velocidad y su coste.
