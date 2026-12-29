# Ajustes, temas y comodidad

[English](../en/settings.md) · [Français](../fr/settings.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Los ajustes

`Ctrl+,` abre las preferencias, con un buscador; cada ajuste muestra su clave. Todo está también en `config.toml`, que solo guarda lo que difiere de los valores por defecto: elimínalo para recuperarlos todos. Un proyecto puede tener los suyos en `.vyron/settings.toml`, pero nunca elige los programas que VYRON inicia, adónde envía el código el asistente, los atajos de teclado ni las actualizaciones.

Lo que VYRON no conoce en `config.toml`, como un ajuste de una versión más reciente, se queda ahí cuando cambias otro. Tus comentarios también: solo se reescriben las líneas de los ajustes cambiados.

Se siguen los archivos `.editorconfig`, antes que las preferencias.

## El idioma

La interfaz habla francés, inglés y español: un clic en el idioma de la barra de estado o de la pantalla de bienvenida.

## Los temas

35 temas, oscuros y claros, elegidos desde la pantalla de bienvenida o las preferencias: los de VYRON, Ayu y Dracula. Cada uno puede cambiar cualquiera de sus 37 colores de código en su tabla `[syntax]`. Un test comprueba que cada color se lee sobre su fondo.

VYRON puede seguir el tema claro u oscuro del sistema: *Preferencias › Apariencia › Seguir el sistema* (`appearance.follow_system`). Entonces guardas un tema para cada uno. Elegir un tema del otro tipo deja de seguirlo. En Linux, responde el escritorio; si no dice nada, se queda el tema elegido.

El terminal puede llevar otro tema que VYRON: el bote de pintura de su barra abre una galería de 33 paletas conocidas (Dracula, Nord, Catppuccin, Solarized…) y de todos los temas de VYRON, también los tuyos. La elección se aplica enseguida a los terminales abiertos; *Como VYRON* vuelve atrás (`terminal.theme`). Un texto que se confundiría con su fondo, como el principio de algunos prompts en un tema claro, se vuelve legible.

La fuente del editor (`appearance.editor_font`), la altura de las líneas, las reglas verticales, los números relativos, la forma del cursor y el minimapa también están en las preferencias. `Ctrl+rueda` agranda el texto del editor.

## La comodidad

- VYRON propone una pausa cada 50 minutos, y cada 20 minutos mirar a lo lejos 20 segundos (*Preferencias › Comodidad*).
- `Ctrl+Alt+Z` deja solo el código.
- Un trabajo largo termina, o un agente espera tu respuesta, mientras estás en otra ventana: VYRON te avisa por la barra de tareas o el Dock por su título, y con una notificación. Solo lleva el nombre del proyecto, y desaparece cuando vuelves; macOS la guarda en su lista y la firma «Editor de Scripts», porque VYRON aún no tiene la firma de Apple. *Preferencias › Comodidad › Avisarme cuando estoy en otra ventana* (`comfort.call_back`) lo quita.
- **Contraste** es el tema con más contraste; **Prisme** mantiene los colores distintos para los ojos daltónicos.
- *Preferencias › Apariencia › Reducir las animaciones* (`appearance.reduce_motion`) pone enseguida en su sitio lo que se mueve: paneles, desplazamiento, cursor.
- `Tab` pasa de un botón a otro: un contorno muestra dónde está el teclado, y la página se desplaza hasta él. `Intro` lo pulsa. En el editor y el terminal, `Tab` escribe: `Ctrl+F6` sale de ellos y pasa de una zona de la ventana a la siguiente; `Ctrl+Mayús+F6` vuelve.
- Un lector de pantalla lee el texto del editor, la línea del cursor y lo que está seleccionado, y puede mover el cursor. En un archivo largo, recibe las líneas que rodean al cursor.

## Los atajos

*Ayuda › Todos los atajos de teclado* los lista todos, para buscar por nombre o por tecla. Las preferencias los cambian, o la tabla `[keybindings]` de `config.toml`: `"editor.rename" = "Mod+R"` (`Mod` es `Cmd` en macOS y `Ctrl` en los demás).

## Tus comandos

Lo que repites a menudo se convierte en un comando tuyo, con un nombre y, si quieres, un atajo. *Edición › Tus comandos* los muestra, los crea y los cambia; no tienes que escribir ningún archivo.

- Los pasos se hacen uno tras otro: un comando de VYRON o de una extensión, una tarea del proyecto, teclas, un texto. Por ejemplo: dar formato, guardar, lanzar las pruebas.
- Una macro grabada se convierte en un comando: *Edición › Guardar la macro como comando* abre sus pasos, para releerlos antes de guardarlos.
- Se lanza con su atajo, con la paleta o con la ventana. La barra de estado dice qué espera; un clic lo detiene.
- Un paso que falla detiene los siguientes, y VYRON dice cuál y por qué. Espera el final de un formato, un guardado, una tarea o una extensión; los demás trabajos siguen por su lado.
- Un paso que abre una ventana o una pregunta también detiene los siguientes: te toca a ti responder. Una tarea solo se lanza en una carpeta de confianza.
- Tus comandos se quedan en tus ajustes: un proyecto no puede añadir ninguno.
