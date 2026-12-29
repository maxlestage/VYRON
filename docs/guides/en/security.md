# Check security

**English** · [Français](../fr/security.md) · [Español](../es/security.md) · [All guides](../../../README.md#guides)

These tools are on the side of defence: they look at your own code and sites, and explain how to fix, never how to attack. Only check a site or a machine you run or may test.

## Your code

- *Tools › Security Scanner*: injections, XSS, weak cryptography, unchecked certificates, risky Docker, Kubernetes, Terraform and GitHub Actions settings. Each finding gives its CWE and how to fix it; the report is saved as SARIF.
- *Tools › Secret History*: keys and tokens in **every commit** of the history, even deleted since: they must be revoked.
- *Code Radar* (`Ctrl+Alt+R`), in its secrets tab: keys and passwords in the code today.
- *Tools › Threat Model*: the AI writes a STRIDE threat model of the project, secrets masked.
- *Dependency Guardian* (`Ctrl+Alt+G`): known flaws of the dependencies.

## Your sites

- *Tools › Web Security Check*: HTTPS, HSTS, CSP, CORS and cookies of one page, a grade, and the configuration that fixes it for nginx, Apache, Caddy or Express.
- *Tools › Security Lab*: visits the pages of your site (GET only) and lists leaks, missing protections and files that should not be public.

## Everyday checks

*Tools › Security Toolkit* gathers ports, TLS certificates, DNS and e-mail records (SPF, DMARC, DKIM), subdomains, password strength and leaks, hashes, e-mail headers, keys and certificates, and attack traces in server logs, with the firewall rules that block them. *Tools › Decoder* takes the layers off an encoded text and reads JSON Web Tokens.

## A file you downloaded

*Security Toolkit › Hashes › Choose a file…* computes its checksums, then reads what its author gives with it, put in the same folder:

- the list of prints (`SHA256SUMS`, `checksums.txt`, `file.zip.sha256`): it says whether the file arrived whole;
- the signature (`.sig`, `.asc`) of the file or of the list: it says whose it is, if you accepted their key;
- `provenance.jsonl`, if it is there: it says from which commit and by which commands the file was made.

VYRON looks for no key on the Internet and accepts none for you. Compare the one it shows with the one the author publishes, then:

- **OpenPGP**: `gpg --import key.asc`, then `gpg --lsign-key` and the name of the key;
- **SSH**: a line `nora@example.com ssh-ed25519 AAAA…` in the file named by `gpg.ssh.allowedSignersFile`, in the Git settings of your account.

## Not for you?

Turn off `layout.security_tools`: these tools leave the menus and the palette.
