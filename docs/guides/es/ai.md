# Trabajar con la IA

[English](../en/ai.md) · [Français](../fr/ai.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

No se envía nada hasta que lo pides, y tú eliges adónde.

## Elegir un modelo

El elemento IA de la barra de estado (o la pantalla de bienvenida) elige el proveedor:

- **gratis y sin clave** para empezar (Pollinations);
- **en tu ordenador**: Ollama o LM Studio, nada sale de él; los modelos de Ollama se descargan desde el mismo menú;
- **una veintena de proveedores** (OpenRouter, Groq, Gemini, Mistral, Anthropic, OpenAI, DeepSeek…) o cualquier servidor compatible con OpenAI.

Una clave pegada en los ajustes se guarda en el llavero del sistema, nunca en el archivo de ajustes. *Guardar y probar* la comprueba. Nunca viaja en claro (`http://`) hacia otro ordenador: solo por `https`, o hacia un modelo de tu máquina.

## Preguntar

- `Ctrl+L` abre el asistente. La selección, o el archivo y la línea del cursor, acompaña la pregunta.
- `@` nombra un archivo, `@selection`, `@problems`, `@diff`, `@terminal`, o lo que saben las herramientas del proyecto: `@hotspots`, `@expertos`, `@tests`, `@historial`…
- Las reglas del proyecto (`AGENTS.md`, `.vyron/rules.md`, `.cursorrules`…) acompañan cada pregunta.

## Cambiar el código

- `Ctrl+Mayús+I` (*Editar con el asistente*): di qué cambiar; el cambio se muestra línea a línea, `Ctrl+Intro` lo acepta, `Esc` lo rechaza.
- El ✦ delante de un problema en *Problemas* lo corrige con la IA.
- Un clic derecho: explicar, documentar, escribir tests, hacer más rápido o más simple, traducir a otro lenguaje.
- *Activar o desactivar las sugerencias de la IA* propone lo que sigue, en gris; `Tab` lo toma.

## Dejar trabajar al agente

El interruptor *Agente* junto a la pregunta le da una tarea. Lee, busca y edita el proyecto, solo ejecuta un comando si lo permites, prueba una corrección con los tests antes y después, y lista cada archivo cambiado: consérvalos o deshazlos. Con *Revisar antes*, no escribe nada hasta que aceptas cada parte.

## Comparar

*IA: comparar modelos* envía una misma petición a cuatro modelos como mucho y muestra lado a lado sus respuestas, su velocidad y su coste.
