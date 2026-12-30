# Bases de datos

[English](../en/databases.md) · [Français](../fr/databases.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

*Herramientas › Database Studio* abre las bases de datos del proyecto: los archivos **SQLite** que encuentra y las direcciones `postgres://`, `mysql://` o `mariadb://` de sus archivos `.env`, o cualquier base que escribas.

## Mirar y cambiar

- **Datos**: las filas por páginas de 200, filtradas por un `WHERE`, ordenadas por una columna. Haz doble clic en una celda para cambiarla y luego aplícalo todo en una transacción; el SQL se muestra antes.
- **Estructura**: columnas, claves, índices. **Relaciones**: las tablas y sus claves foráneas dibujadas.
- **SQL**: varias sentencias, un historial, `Ctrl+Intro`; exportar como CSV, JSON o `INSERT`; el plan de la consulta.
- La **IA** escribe SQL a partir de una frase, explica una consulta y dice qué índice crear.

## Ir con cuidado

- **Solo lectura** está marcada al empezar.
- `UPDATE` o `DELETE` sin `WHERE`, `DROP` y `TRUNCATE` piden confirmación.
- Las contraseñas se ocultan dondequiera que se muestre una dirección.
- La conexión se cifra siempre que el servidor puede; su estado real aparece junto a la dirección. Hacia otro ordenador, el certificado del servidor se comprueba por defecto: `?sslrootcert=autoridad.pem` lo comprueba con tu autoridad, `?sslmode=require` cifra sin comprobarlo. `?sslmode=verify-full` lo exige también en tu máquina.

## Ver cómo está

La pestaña *Estado* dice lo que ocupa la base, tabla por tabla. En un servidor también muestra quién está conectado, qué ejecuta cada uno, desde cuándo y quién espera a quién, y luego los índices que nada usa. Mirar no cambia nada.

- *Buscar daños* comprueba un archivo SQLite, o las tablas de MySQL y MariaDB.
- *Limpiar* devuelve el espacio de lo borrado y vuelve a contar las tablas.
- *Detener su consulta* detiene lo que ejecuta otra conexión, sin cerrarla. El servidor tiene que permitírtelo.

Limpiar y detener piden dos clics, con *Solo lectura* desmarcada. Un índice se quita con un SQL que lees antes de ejecutarlo.

## Comparar y auditar

- **Comparar** enfrenta el esquema con otra base y escribe el SQL de migración; la otra base solo se abre en lectura.
- **Auditoría** encuentra datos personales, contraseñas en claro, números de tarjeta y tokens guardados tal cual, con la corrección; los valores siguen ocultos.
