# Changelog

## Unreleased

### Français

Première version publiée de VYRON, un éditeur de code pour Linux, Windows et macOS. C'est une préversion : essayez-la, et gardez une copie de ce qui compte.

- **Comprendre un projet** : sa santé dès l'accueil, ses points chauds, qui connaît quel code, ses dépendances.
- **Écrire** : plusieurs curseurs, repliage, vue divisée, serveurs de langage installés quand vous le demandez.
- **Lancer et déboguer** : Rust, C, C++, Python, Go et Rythme. En Rust, en Rythme, en Go et en Python, un clic au bout de la ligne lance le programme ou un test ; dans un script, le clic est sur la première ligne (`#!/bin/sh`), et les scripts Shell du projet sont dans ses tâches. ShellCheck trouve leurs erreurs et shfmt les met en forme, une fois installés par vos soins.
- **Git** : l'historique, le rebase, les conflits ; un projet en ligne s'ouvre, et vos changements s'y publient, sans le cloner.
- **Un très gros projet en ligne** peut s'ouvrir sans tout télécharger : vous choisissez ses dossiers, et vous voyez ce qui est resté en ligne. Pas encore essayé sur les vrais sites.
- **Des extensions**, chacune avec les seules permissions que vous accordez. Vous pouvez en écrire une dans un seul fichier, en Rythme.
- **L'IA de votre choix**, locale ou en ligne : VYRON cache les secrets qu'il reconnaît dans ce qu'il envoie à un modèle ; son agent liste chaque fichier qu'il modifie ou efface, à garder ou à annuler, et vous les retrouvez pendant 30 jours.
- **Rien de ce que contient un dossier ne s'exécute** tant que vous ne l'avez pas approuvé. La seule exception : ce que vous tapez vous-même dans le terminal s'exécute.

À savoir :

- Les installateurs ne sont pas signés par Apple ni Microsoft. macOS refuse d'abord d'ouvrir VYRON : Réglages Système › Confidentialité et sécurité › Ouvrir quand même. Windows peut afficher SmartScreen : Informations complémentaires, puis Exécuter quand même.
- Quel fichier prendre et comment l'installer : https://github.com/maxlestage/VYRON/blob/master/docs/guides/fr/install.md
- La publication d'un projet en ligne a été essayée avec de faux serveurs, pas encore sur les vrais sites : vérifiez là-bas ce qui est arrivé.
- Avant une commande de l'agent, VYRON copie les fichiers du projet que Git ne pourrait pas rendre. Ce qu'elle change dans les dossiers qu'il ne copie pas (il les nomme), ou hors du projet, ne se retrouve pas.
- Les copies de ce que l'agent change prennent 1 Go au plus. Elles restent sur votre ordinateur et ne sont pas chiffrées.
- Un agent externe, que vous ajoutez vous-même, lit sa copie du projet telle quelle : un secret écrit dans votre code n'y est pas caché. Il peut aussi agir hors de cette copie. Aucun vrai agent externe n'a encore été essayé.
- La suite de tests tourne sous Linux et Windows ; sous macOS, une partie seulement. Les essais avec de vrais serveurs de langage, débogueurs et bases de données ne tournent que sous Linux.
- Sous Linux, il faut glibc 2.39 ou plus récente (Ubuntu 24.04, Debian 13, Fedora 40).
- La licence permet seulement d'évaluer VYRON à titre privé : tout autre usage, le travail compris, demande une autorisation écrite.
- Vous aviez un paquet d'essai ? Installez celui-ci par-dessus : vos réglages restent.
- Si vous rouvrez ensuite un ancien paquet d'essai, VYRON peut vous redemander votre confiance pour certains dossiers.

### English

The first released version of VYRON, a code editor for Linux, Windows and macOS. It is a preview: try it, and keep a copy of what matters.

- **Understand a project**: its health on the welcome screen, its hot spots, who knows which code, its dependencies.
- **Write**: several carets, folding, a split view, language servers installed when you ask.
- **Run and debug**: Rust, C, C++, Python, Go and Rythme. In Rust, Rythme, Go and Python, a click at the end of the line runs the program or a test; in a script, the click is on the first line (`#!/bin/sh`), and the shell scripts of the project are in its tasks. ShellCheck finds their mistakes and shfmt formats them, once you install them.
- **Git**: history, rebase, conflicts; an online project opens, and your changes are published to it, without cloning it.
- **A very large online project** can open without downloading everything: you choose its folders, and you see what stayed online. Not tried yet on the real sites.
- **Extensions**, each with only the permissions you grant. You can write one in a single file, in Rythme.
- **The AI of your choice**, local or online: VYRON hides the secrets it recognizes in what it sends to a model; its agent lists each file it changes or deletes, for you to keep or undo, and you can find them again for 30 days.
- **Nothing a folder holds runs** until you trust it. The only exception: what you type yourself in the terminal runs.

Good to know:

- The installers are not signed by Apple or Microsoft. macOS first refuses to open VYRON: System Settings › Privacy & Security › Open Anyway. Windows may show SmartScreen: More info, then Run anyway.
- Which file to take and how to install it: https://github.com/maxlestage/VYRON/blob/master/docs/guides/en/install.md
- Publishing an online project was tried with fake servers, not yet on the real sites: check there what arrived.
- Before a command of the agent, VYRON copies the project files that Git could not give back. What it changes in the folders VYRON does not copy (it names them), or outside the project, cannot be found again.
- The copies of what the agent changes take 1 GB at most. They stay on your computer and are not encrypted.
- An external agent, which you add yourself, reads its copy of the project as it is: a secret written in your code is not hidden there. It can also act outside that copy. No real external agent has been tried yet.
- The test suite runs on Linux and Windows; on macOS, only part of it. The tests with real language servers, debuggers and databases run only on Linux.
- On Linux, glibc 2.39 or newer is needed (Ubuntu 24.04, Debian 13, Fedora 40).
- The license only lets you evaluate VYRON privately: any other use, work included, needs a written permission.
- Did you have a trial package? Install this one over it: your settings stay.
- If you then open an old trial package again, VYRON may ask for your trust again for some folders.

### Español

La primera versión publicada de VYRON, un editor de código para Linux, Windows y macOS. Es una versión preliminar: pruébala y guarda una copia de lo importante.

- **Entender un proyecto**: su salud desde el inicio, sus puntos calientes, quién conoce qué código, sus dependencias.
- **Escribir**: varios cursores, plegado, vista dividida, servidores de lenguaje instalados cuando lo pides.
- **Ejecutar y depurar**: Rust, C, C++, Python, Go y Rythme. En Rust, en Rythme, en Go y en Python, un clic al final de la línea ejecuta el programa o un test; en un script, el clic está en la primera línea (`#!/bin/sh`), y los scripts de Shell del proyecto están en sus tareas. ShellCheck encuentra sus errores y shfmt les da formato, cuando los instalas.
- **Git**: el historial, el rebase, los conflictos; un proyecto en línea se abre, y tus cambios se publican en él, sin clonarlo.
- **Un proyecto en línea muy grande** puede abrirse sin descargarlo todo: eliges sus carpetas y ves lo que se ha quedado en línea. Aún sin probar en los sitios reales.
- **Extensiones**, cada una solo con los permisos que concedes. Puedes escribir una en un solo archivo, en Rythme.
- **La IA que elijas**, local o en línea: VYRON oculta los secretos que reconoce en lo que envía a un modelo; su agente enumera cada archivo que cambia o elimina, para que lo conserves o lo deshagas, y puedes recuperarlos durante 30 días.
- **Nada de lo que contiene una carpeta se ejecuta** hasta que la apruebes. La única excepción: lo que tú escribes en la terminal se ejecuta.

Conviene saber:

- Los instaladores no están firmados por Apple ni Microsoft. macOS se niega primero a abrir VYRON: Ajustes del Sistema › Privacidad y seguridad › Abrir igualmente. Windows puede mostrar SmartScreen: Más información y luego Ejecutar de todas formas.
- Qué archivo elegir y cómo instalarlo: https://github.com/maxlestage/VYRON/blob/master/docs/guides/es/install.md
- La publicación de un proyecto en línea se ha probado con servidores falsos, todavía no en los sitios reales: comprueba allí lo que ha llegado.
- Antes de un comando del agente, VYRON copia los archivos del proyecto que Git no podría devolver. Lo que cambie en las carpetas que VYRON no copia (las nombra), o fuera del proyecto, no se puede recuperar.
- Las copias de lo que cambia el agente ocupan 1 GB como máximo. Se quedan en tu ordenador y no están cifradas.
- Un agente externo, que añades tú, lee su copia del proyecto tal cual: un secreto escrito en tu código no se oculta en ella. También puede actuar fuera de esa copia. Todavía no se ha probado ningún agente externo real.
- La batería de pruebas se ejecuta en Linux y Windows; en macOS, solo una parte. Las pruebas con servidores de lenguaje, depuradores y bases de datos reales solo se ejecutan en Linux.
- En Linux hace falta glibc 2.39 o más reciente (Ubuntu 24.04, Debian 13, Fedora 40).
- La licencia solo te permite evaluar VYRON de forma privada: cualquier otro uso, incluido el trabajo, requiere un permiso por escrito.
- ¿Tenías un paquete de prueba? Instala este encima: tus ajustes se conservan.
- Si después vuelves a abrir un paquete de prueba antiguo, VYRON puede pedirte de nuevo tu confianza para algunas carpetas.
