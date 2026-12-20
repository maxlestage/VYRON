# Instalar VYRON

[English](../en/install.md) · [Français](../fr/install.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

VYRON funciona en Linux (x86_64 y ARM), Windows y macOS (Apple silicon e Intel).

## Descargarlo

Las versiones publicadas están en la [página de releases](https://github.com/maxlestage/VYRON/releases), con sus notas y un archivo `SHA256SUMS`. Entre dos versiones, cada ejecución del workflow `CI` en GitHub lleva los mismos archivos, en sus Artifacts.

| Sistema | Archivo | Cómo |
| --- | --- | --- |
| Debian, Ubuntu | `vyron_<version>_amd64.deb`, `_arm64.deb` | `sudo apt install ./vyron_….deb` |
| Fedora, openSUSE | `vyron-<version>-1.x86_64.rpm`, `.aarch64.rpm` | `sudo dnf install ./vyron-….rpm` |
| Cualquier Linux | `VYRON-<version>-x86_64.AppImage`, `-aarch64.AppImage` | `chmod +x` y ábrelo |
| macOS | `VYRON-<version>-arm64.dmg`, `-x86_64.dmg` | ábrelo y arrastra VYRON a Aplicaciones |
| Windows | `VYRON-<version>-x86_64.msi` | ábrelo; VYRON aparece en el menú Inicio |

El programa solo también está (`.tar.gz`, o `.zip` para Windows). Linux necesita glibc 2.39 o más reciente (Ubuntu 24.04, Debian 13, Fedora 40 y posteriores).

## La primera apertura

Los instaladores aún no están firmados:

- **macOS** pide confirmar: *Ajustes del Sistema › Privacidad y seguridad › Abrir igualmente*, o `xattr -cr /Applications/VYRON.app`.
- **Windows** puede mostrar SmartScreen: *Más información* y luego *Ejecutar de todas formas*.

## Actualizar y desinstalar

VYRON busca por sí mismo una versión nueva al arrancar y luego una vez al día (Preferencias › Actualizaciones para detenerlo o recibir también las versiones preliminares), y la ofrece en la barra de estado; Ayuda › Buscar actualizaciones… lo hace en el acto. No se descarga ni se instala nada sin tu permiso.

La lista de archivos de una versión está firmada con la clave de VYRON y cada archivo se comprueba (SHA-256) antes de instalarse: una versión firmada con otra clave no se ofrece. El programa de un archivo comprimido o una AppImage se sustituye y VYRON se reinicia; para un `.dmg`, un `.msi`, un `.deb` o un `.rpm`, el nuevo instalador se descarga en Descargas y se abre.

Esta lista caduca un año después de firmarse: una versión cuya lista ha caducado no se ofrece; descarga entonces VYRON desde su web.

Un paquete más reciente también puede instalarse a mano, igual que el primero. `vyron --version` dice cuál tienes. Para quitarlo: `sudo apt remove vyron`, `sudo dnf remove vyron`, Configuración › Aplicaciones en Windows, o la papelera en macOS.

Tus ajustes se quedan en su carpeta (`~/.config/vyron` en Linux, `~/Library/Application Support/dev.vyron.VYRON` en macOS).

## Las versiones

VYRON se numera `0.x` hasta la 1.0. Una versión con un `-` (`0.3.0-beta.1`) es una versión preliminar; la versión estable que sigue la sustituye.
