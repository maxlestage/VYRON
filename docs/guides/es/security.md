# Revisar la seguridad

[English](../en/security.md) · [Français](../fr/security.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Estas herramientas están del lado de la defensa: miran tu propio código y tus propios sitios, y explican cómo corregir, nunca cómo atacar. Revisa solo un sitio o una máquina que gestionas o que puedes probar.

## Tu código

- *Herramientas › Security Scanner*: inyecciones, XSS, criptografía débil, certificados sin comprobar, ajustes arriesgados de Docker, Kubernetes, Terraform y GitHub Actions. Cada hallazgo da su CWE y cómo corregirlo; el informe se guarda en SARIF.
- *Herramientas › Secret History*: las claves y tokens de **cada commit** del historial, incluso borrados después: hay que revocarlos.
- *Code Radar* (`Ctrl+Alt+R`), en su pestaña de secretos: las claves y contraseñas que hay hoy en el código.
- *Herramientas › Threat Model*: la IA escribe un modelo de amenazas STRIDE del proyecto, con los secretos ocultos.
- *Dependency Guardian* (`Ctrl+Alt+G`): los fallos conocidos de las dependencias.

## Tus sitios

- *Herramientas › Web Security Check*: HTTPS, HSTS, CSP, CORS y cookies de una página, una nota, y la configuración que lo corrige para nginx, Apache, Caddy o Express.
- *Herramientas › Security Lab*: recorre las páginas de tu sitio (solo GET) y lista fugas, protecciones que faltan y archivos que no deberían ser públicos.

## Las revisiones del día a día

*Herramientas › Security Toolkit* reúne puertos, certificados TLS, registros DNS y de correo (SPF, DMARC, DKIM), subdominios, solidez y filtración de contraseñas, hashes, cabeceras de correo, claves y certificados, y rastros de ataque en los registros de un servidor, con las reglas de cortafuegos que los bloquean. *Herramientas › Decoder* quita las capas de un texto codificado y lee los JSON Web Tokens.

## Un archivo que has descargado

*Security Toolkit › Hashes › Elegir un archivo…* calcula sus sumas de comprobación y luego lee lo que su autor da con él, puesto en la misma carpeta:

- la lista de huellas (`SHA256SUMS`, `checksums.txt`, `archivo.zip.sha256`): dice si el archivo llegó entero;
- la firma (`.sig`, `.asc`) del archivo o de la lista: dice de quién es, si aceptaste su clave;
- `provenance.jsonl`, si está: dice de qué commit y con qué comandos se hizo el archivo.

VYRON no busca ninguna clave en Internet ni acepta ninguna por ti. Compara la que muestra con la que publica el autor, y después:

- **OpenPGP**: `gpg --import clave.asc`, luego `gpg --lsign-key` y el nombre de la clave;
- **SSH**: una línea `nora@example.com ssh-ed25519 AAAA…` en el archivo que nombra `gpg.ssh.allowedSignersFile`, en los ajustes de Git de tu cuenta.

## ¿No es para ti?

Desactiva `layout.security_tools`: estas herramientas salen de los menús y de la paleta.
