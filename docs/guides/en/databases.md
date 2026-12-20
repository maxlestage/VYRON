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

## Compare and audit

- **Compare** sets the schema against another database and writes the migration SQL; the other one is only opened read only.
- **Audit** finds personal data, passwords in clear, card numbers and tokens stored as is, with the fix; values stay masked.
