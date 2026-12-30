# Changelog

## Unreleased

### Français

Première version publiée de VYRON, un éditeur de code pour Linux, Windows et macOS. C'est une préversion : essayez-la, et gardez une copie de ce qui compte.

- **Comprendre un projet** : sa santé dès l'accueil, ses points chauds, qui connaît quel code, ses dépendances, et les règles qu'il donne à son architecture.
- **Écrire** : plusieurs curseurs, repliage, vue divisée, serveurs de langage installés quand vous le demandez.
- **Lancer et déboguer** : Rust, C, C++, Python, Go, JavaScript, TypeScript et Rythme. En Rust, en Rythme, en Go et en Python, un clic au bout de la ligne lance le programme ou un test ; dans un script, le clic est sur la première ligne (`#!/bin/sh`), et les scripts Shell du projet sont dans ses tâches. ShellCheck trouve leurs erreurs et shfmt les met en forme, une fois installés par vos soins.
- **Git** : l'historique, le rebase, les conflits ; un projet en ligne s'ouvre, et vos changements s'y publient, sans le cloner.
- **Un très gros projet en ligne** peut s'ouvrir sans tout télécharger : vous choisissez ses dossiers, et vous voyez ce qui est resté en ligne. Pas encore essayé sur les vrais sites.
- **Ailleurs que chez vous** : un dossier d'un autre ordinateur par SSH, ou un projet dans son conteneur de développement (Docker ou Podman, essayés sous Linux).
- **Construire et livrer** : des enchaînements d'étapes, dessinés, qui gardent ce qu'ils fabriquent avec son origine ; la CI de vos sites, suivie d'ici ; le numéro, les notes et les fichiers d'une version, envoyés après un oui.
- **À plusieurs** : les notes et les tâches du projet, les demandes de fusion, et, si vous le voulez, un serveur à vous (`vyron-server`) avec sa console pour téléphone et des ordinateurs qui travaillent pour l'équipe (`vyron-worker`). Essayé sur un seul ordinateur, pas encore par une vraie équipe.
- **Des extensions**, chacune avec les seules permissions que vous accordez. Vous pouvez en écrire une dans un seul fichier, en Rythme ou en Go.
- **L'IA de votre choix**, locale ou en ligne : VYRON cache les secrets qu'il reconnaît dans ce qu'il envoie à un modèle ; son agent liste chaque fichier qu'il modifie ou efface, à garder ou à annuler, et vous les retrouvez pendant 30 jours. Il peut travailler dans une copie du projet, derrière un mur sous Linux et macOS, et « Terminé » dit ce que VYRON a vu prouvé. Un agent d'un autre peut aussi travailler dans une copie.
- **Rien de ce que contient un dossier ne s'exécute** tant que vous ne l'avez pas approuvé. La seule exception : ce que vous tapez vous-même dans le terminal s'exécute.

À savoir :

- Les installateurs ne sont pas signés par Apple ni Microsoft. macOS refuse d'abord d'ouvrir VYRON : Réglages Système › Confidentialité et sécurité › Ouvrir quand même. Windows peut afficher SmartScreen : Informations complémentaires, puis Exécuter quand même.
- Quel fichier prendre et comment l'installer : https://github.com/maxlestage/VYRON/blob/master/docs/guides/fr/install.md
- La publication d'un projet en ligne a été essayée avec de faux serveurs, pas encore sur les vrais sites : vérifiez là-bas ce qui est arrivé.
- Avant une commande de l'agent, VYRON copie les fichiers du projet que Git ne pourrait pas rendre. Ce qu'elle change dans les dossiers qu'il ne copie pas (il les nomme), ou hors du projet, ne se retrouve pas.
- Les copies de ce que l'agent change prennent 1 Go au plus. Elles restent sur votre ordinateur et ne sont pas chiffrées.
- Un agent externe, que vous ajoutez vous-même, lit sa copie du projet telle quelle : un secret écrit dans votre code n'y est pas caché. Il peut aussi agir hors de cette copie. Deux vrais agents ont été essayés, sous Linux et avec un modèle imité.
- La suite de tests tourne sous Linux, Windows et macOS. Les essais avec de vrais serveurs de langage, débogueurs et bases de données ne tournent que sous Linux.
- Sous Linux, il faut glibc 2.39 ou plus récente (Ubuntu 24.04, Debian 13, Fedora 40).
- La licence permet seulement d'évaluer VYRON à titre privé : tout autre usage, le travail compris, demande une autorisation écrite.
- Vous aviez un paquet d'essai ? Installez celui-ci par-dessus : vos réglages restent.
- Si vous rouvrez ensuite un ancien paquet d'essai, VYRON peut vous redemander votre confiance pour certains dossiers.

### English

The first released version of VYRON, a code editor for Linux, Windows and macOS. It is a preview: try it, and keep a copy of what matters.

- **Understand a project**: its health on the welcome screen, its hot spots, who knows which code, its dependencies, and the rules it gives its architecture.
- **Write**: several carets, folding, a split view, language servers installed when you ask.
- **Run and debug**: Rust, C, C++, Python, Go, JavaScript, TypeScript and Rythme. In Rust, Rythme, Go and Python, a click at the end of the line runs the program or a test; in a script, the click is on the first line (`#!/bin/sh`), and the shell scripts of the project are in its tasks. ShellCheck finds their mistakes and shfmt formats them, once you install them.
- **Git**: history, rebase, conflicts; an online project opens, and your changes are published to it, without cloning it.
- **A very large online project** can open without downloading everything: you choose its folders, and you see what stayed online. Not tried yet on the real sites.
- **Somewhere else than here**: a folder of another computer by SSH, or a project in its dev container (Docker or Podman, tried on Linux).
- **Build and deliver**: workflows of steps, drawn, that keep what they make with where it comes from; the CI of your sites, followed from here; the number, the notes and the files of a version, sent after a yes.
- **Together**: the notes and the tasks of the project, the merge requests, and, if you want it, a server of your own (`vyron-server`) with its console for a phone and computers that work for the team (`vyron-worker`). Tried on one computer, not yet by a real team.
- **Extensions**, each with only the permissions you grant. You can write one in a single file, in Rythme or in Go.
- **The AI of your choice**, local or online: VYRON hides the secrets it recognizes in what it sends to a model; its agent lists each file it changes or deletes, for you to keep or undo, and you can find them again for 30 days. It can work in a copy of the project, behind a wall on Linux and macOS, and “Done” says what VYRON saw proved. An agent made by others can work in a copy too.
- **Nothing a folder holds runs** until you trust it. The only exception: what you type yourself in the terminal runs.

Good to know:

- The installers are not signed by Apple or Microsoft. macOS first refuses to open VYRON: System Settings › Privacy & Security › Open Anyway. Windows may show SmartScreen: More info, then Run anyway.
- Which file to take and how to install it: https://github.com/maxlestage/VYRON/blob/master/docs/guides/en/install.md
- Publishing an online project was tried with fake servers, not yet on the real sites: check there what arrived.
- Before a command of the agent, VYRON copies the project files that Git could not give back. What it changes in the folders VYRON does not copy (it names them), or outside the project, cannot be found again.
- The copies of what the agent changes take 1 GB at most. They stay on your computer and are not encrypted.
- An external agent, which you add yourself, reads its copy of the project as it is: a secret written in your code is not hidden there. It can also act outside that copy. Two real agents were tried, on Linux and with an imitated model.
- The test suite runs on Linux, Windows and macOS. The tests with real language servers, debuggers and databases run only on Linux.
- On Linux, glibc 2.39 or newer is needed (Ubuntu 24.04, Debian 13, Fedora 40).
- The license only lets you evaluate VYRON privately: any other use, work included, needs a written permission.
- Did you have a trial package? Install this one over it: your settings stay.
- If you then open an old trial package again, VYRON may ask for your trust again for some folders.

### Español

La primera versión publicada de VYRON, un editor de código para Linux, Windows y macOS. Es una versión preliminar: pruébala y guarda una copia de lo importante.

- **Entender un proyecto**: su salud desde el inicio, sus puntos calientes, quién conoce qué código, sus dependencias, y las reglas que da a su arquitectura.
- **Escribir**: varios cursores, plegado, vista dividida, servidores de lenguaje instalados cuando lo pides.
- **Ejecutar y depurar**: Rust, C, C++, Python, Go, JavaScript, TypeScript y Rythme. En Rust, en Rythme, en Go y en Python, un clic al final de la línea ejecuta el programa o un test; en un script, el clic está en la primera línea (`#!/bin/sh`), y los scripts de Shell del proyecto están en sus tareas. ShellCheck encuentra sus errores y shfmt les da formato, cuando los instalas.
- **Git**: el historial, el rebase, los conflictos; un proyecto en línea se abre, y tus cambios se publican en él, sin clonarlo.
- **Un proyecto en línea muy grande** puede abrirse sin descargarlo todo: eliges sus carpetas y ves lo que se ha quedado en línea. Aún sin probar en los sitios reales.
- **Fuera de tu ordenador**: una carpeta de otro ordenador por SSH, o un proyecto en su contenedor de desarrollo (Docker o Podman, probados en Linux).
- **Construir y entregar**: flujos de pasos, dibujados, que guardan lo que hacen con su origen; la CI de tus sitios, seguida desde aquí; el número, las notas y los archivos de una versión, enviados tras un sí.
- **En equipo**: las notas y las tareas del proyecto, las solicitudes de fusión y, si quieres, un servidor tuyo (`vyron-server`) con su consola para el teléfono y ordenadores que trabajan para el equipo (`vyron-worker`). Probado en un solo ordenador, aún no por un equipo real.
- **Extensiones**, cada una solo con los permisos que concedes. Puedes escribir una en un solo archivo, en Rythme o en Go.
- **La IA que elijas**, local o en línea: VYRON oculta los secretos que reconoce en lo que envía a un modelo; su agente enumera cada archivo que cambia o elimina, para que lo conserves o lo deshagas, y puedes recuperarlos durante 30 días. Puede trabajar en una copia del proyecto, tras un muro en Linux y macOS, y «Terminado» dice lo que VYRON vio probado. Un agente hecho por otros también puede trabajar en una copia.
- **Nada de lo que contiene una carpeta se ejecuta** hasta que la apruebes. La única excepción: lo que tú escribes en la terminal se ejecuta.

Conviene saber:

- Los instaladores no están firmados por Apple ni Microsoft. macOS se niega primero a abrir VYRON: Ajustes del Sistema › Privacidad y seguridad › Abrir igualmente. Windows puede mostrar SmartScreen: Más información y luego Ejecutar de todas formas.
- Qué archivo elegir y cómo instalarlo: https://github.com/maxlestage/VYRON/blob/master/docs/guides/es/install.md
- La publicación de un proyecto en línea se ha probado con servidores falsos, todavía no en los sitios reales: comprueba allí lo que ha llegado.
- Antes de un comando del agente, VYRON copia los archivos del proyecto que Git no podría devolver. Lo que cambie en las carpetas que VYRON no copia (las nombra), o fuera del proyecto, no se puede recuperar.
- Las copias de lo que cambia el agente ocupan 1 GB como máximo. Se quedan en tu ordenador y no están cifradas.
- Un agente externo, que añades tú, lee su copia del proyecto tal cual: un secreto escrito en tu código no se oculta en ella. También puede actuar fuera de esa copia. Se han probado dos agentes reales, en Linux y con un modelo imitado.
- La batería de pruebas se ejecuta en Linux, Windows y macOS. Las pruebas con servidores de lenguaje, depuradores y bases de datos reales solo se ejecutan en Linux.
- En Linux hace falta glibc 2.39 o más reciente (Ubuntu 24.04, Debian 13, Fedora 40).
- La licencia solo te permite evaluar VYRON de forma privada: cualquier otro uso, incluido el trabajo, requiere un permiso por escrito.
- ¿Tenías un paquete de prueba? Instala este encima: tus ajustes se conservan.
- Si después vuelves a abrir un paquete de prueba antiguo, VYRON puede pedirte de nuevo tu confianza para algunas carpetas.
