# Databases

**English** · [Français](../fr/databases.md) · [Español](../es/databases.md) · [All guides](../../../README.md#guides)

*Tools › Database Studio* opens the databases of the project: the **SQLite** files it finds and the `postgres://`, `mysql://` or `mariadb://` addresses of its `.env` files, or any database you type.

## Look and change

- **Data**: rows by pages of 200, filtered by a `WHERE`, sorted by a column. Double-click a cell to change it, then apply everything in one transaction; the SQL shows first.
- **Structure**: columns, keys, indexes. **Relations**: the tables and their foreign keys drawn.
- **SQL**: several statements, a history, `Ctrl+Enter`; export as CSV, JSON or `INSERT`; the query plan.
- The **AI** writes SQL from a sentence, explains a query, and says which index to create.

## Stay safe

- **Read only** is ticked to start with.
- `UPDATE` or `DELETE` without `WHERE`, `DROP` and `TRUNCATE` ask for confirmation.
- Passwords are hidden wherever an address is shown.
- The connection is encrypted whenever the server can; its real state shows beside the address. To another computer, the certificate of the server is checked by default: `?sslrootcert=authority.pem` checks it with your authority, `?sslmode=require` encrypts without checking it. `?sslmode=verify-full` demands it on your machine too.

## See how it is doing

The *Health* tab says what the database takes, table by table. On a server, it also shows who is connected, what each one runs, for how long and who waits for whom, then the indexes nothing uses. Looking changes nothing.

- *Look for damage* checks a SQLite file, or the tables of MySQL and MariaDB.
- *Clean* gives back the room of what was deleted and counts the tables again.
- *Stop its query* stops what another connection runs, without closing it. The server must let you.

Cleaning and stopping take two clicks, with *Read only* unticked. An index is taken away with SQL that you read before running it.

## Compare and audit

- **Compare** sets the schema against another database and writes the migration SQL; the other one is only opened read only.
- **Audit** finds personal data, passwords in clear, card numbers and tokens stored as is, with the fix; values stay masked.
