#!/usr/bin/env bash
# The figures of the repository, measured again from one command, as a
# Markdown page (docs/chiffres.md is its output, kept with the commit it
# was measured on):
#
#   scripts/chiffres.sh > docs/chiffres.md
#
# The audits and roadmaps keep the figures of their own day; this page is
# the one to read for today's. Lines are counted as `wc -l` counts them
# (blank lines and comments included). "Code" is every `.rs` file of a
# crate except its `tests/` folder and its `tests.rs` files; the tests
# written inside a module (`mod tests`) stay in the code, as they do in
# the audits. Needs git, find, awk and grep; runs from anywhere in the
# repository.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# Lines of the files given on standard input, 0 when there are none.
lines() { tr '\n' '\0' | xargs -0 cat 2>/dev/null | wc -l | tr -d ' '; }
# A number with a space every three digits, the French way.
fr() { awk -v n="$1" 'BEGIN { s = ""; while (length(n) > 3) { s = " " substr(n, length(n) - 2) s; n = substr(n, 1, length(n) - 3) } print n s }'; }
code_files() { find "$1" -name '*.rs' -not -path '*/tests/*' -not -name 'tests.rs'; }
test_files() { find "$1" -name '*.rs' \( -path '*/tests/*' -o -name 'tests.rs' \); }
# Threads started by hand in the code of the program, the measure of B-01:
# "all" of them, then those started by `thread::spawn`, which stops the
# program when the system cannot start one. The tests are left out: their
# files, and a module's `#[cfg(test)]` part, which ends its file.
threads() {
  code_files "$1" | while read -r f; do
    awk -v f="$f" '/^#\[cfg\(test\)\]/ { exit }
      /^[[:space:]]*\/\// { next }
      /thread::Builder::new\(\)/ { all++ }
      /thread::spawn\(/ { all++; spawn++ }
      END { print all + 0, spawn + 0 }' "$f"
  done | awk '{ all += $1; spawn += $2 } END { print all + 0, spawn + 0 }'
}
# "<all> (<spawn> by thread::spawn)", or the number alone when it is 0.
threads_said() {
  read -r all spawn <<< "$(threads "$1")"
  if [ "$spawn" -gt 0 ]; then printf '%s (%s par `thread::spawn`)' "$all" "$spawn"; else printf '%s' "$all"; fi
}

commit=$(git rev-parse --short HEAD)
day=$(git log -1 --format=%cd --date=format:%d/%m/%Y)
commits=$(git rev-list --count HEAD)
crates=$(find crates -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d ' ')
code=$(code_files crates | lines)
tests=$(test_files crates | lines)
fns=$(grep -rn "#\[test\]" crates --include='*.rs' | wc -l | tr -d ' ')
ignored=$(grep -rn "#\[ignore" crates --include='*.rs' | wc -l | tr -d ' ')
ui=$(code_files crates/vyron-ui | lines)
fields=$(awk '/pub struct Workbench/{s=1;next} s&&/^\}/{exit} s&&/^    [a-z(].*: /{n++} END{print n+0}' crates/vyron-ui/src/workbench.rs)
run=$(awk '/    pub fn run\(&mut self, command: CommandId\)/{s=NR} s&&NR>s&&/^    \}$/{print NR-s+1; exit}' crates/vyron-ui/src/workbench.rs)
commands=$(sed -n 's/.*pub const ALL: \[CommandId; \([0-9]*\)\].*/\1/p' crates/vyron-core/src/command.rs)
channels=$(grep -rn "mpsc::\(sync_\)\?channel" crates --include='*.rs' | grep -v "/tests/" | grep -vc "tests\.rs" || true)
http=$(grep -rln "Agent::config_builder" crates --include='*.rs' | grep -v "/tests/" | grep -vc "tests\.rs" || true)

cat <<EOF
# Les chiffres de VYRON

Mesurés le $day sur le commit \`$commit\` de la branche \`logiciel\`, par \`scripts/chiffres.sh\`. Les audits et les feuilles de route gardent les chiffres de leur jour ; c'est cette page qui donne ceux d'aujourd'hui. Pour la refaire : \`scripts/chiffres.sh > docs/chiffres.md\`.

Les lignes sont comptées comme \`wc -l\` les compte (lignes vides et commentaires compris). Le **code** est tout fichier \`.rs\` d'une crate hors de son dossier \`tests/\` et de ses fichiers \`tests.rs\` ; les tests écrits dans un module (\`mod tests\`) restent comptés dans le code, comme dans les audits.

## En bref

| Mesure | Valeur |
|---|---|
| Commits | $(fr "$commits") |
| Crates | $crates |
| Lignes de Rust | $(fr $((code + tests))), dont $(fr "$code") de code et $(fr "$tests") de tests à part |
| \`vyron-ui\` | $(fr "$ui") lignes de code, $(( ui * 100 / code )) % du code |
| Fonctions de test | $(fr "$fns"), dont $ignored marquées \`#[ignore]\` (vrais serveurs, lancées par la CI) |
| Commandes | $commands |
| \`Workbench\` | $fields champs ; \`Workbench::run\` fait $(fr "$run") lignes |
| Fils lancés à la main dans le code du programme (B-01) | $(threads_said crates) |
| Canaux \`mpsc\` hors tests | $channels |
| Fichiers qui configurent un client HTTP (B-02) | $http |

## Crate par crate

Les crates de VYRON dont chacune dépend (\`[dependencies]\`, sans le préfixe \`vyron-\`).

| Crate | Code | Tests à part | Fonctions de test | Fichiers | Fils à la main | Dépend de |
|---|---:|---:|---:|---:|---:|---|
EOF
for dir in crates/*/; do
  dir=${dir%/}
  name=$(basename "$dir")
  deps=$(sed -n '/^\[dependencies\]/,/^\[/p' "$dir/Cargo.toml" | { grep -o '^vyron-[a-z-]*' || true; } | sed 's/^vyron-//' | sort | tr '\n' ' ' | sed 's/ $//; s/ /, /g')
  printf '| `%s` | %s | %s | %s | %s | %s | %s |\n' "$name" \
    "$(fr "$(code_files "$dir" | lines)")" "$(fr "$(test_files "$dir" | lines)")" \
    "$(grep -rn "#\[test\]" "$dir" --include='*.rs' | wc -l | tr -d ' ')" \
    "$(code_files "$dir" | wc -l | tr -d ' ')" "$(threads_said "$dir")" "${deps:-—}"
done

cat <<EOF

## Les plus gros fichiers de code

| Fichier | Lignes |
|---|---:|
EOF
code_files crates | while read -r f; do printf '%s %s\n' "$(wc -l < "$f" | tr -d ' ')" "$f"; done \
  | sort -rn | head -12 | while read -r n f; do printf '| `%s` | %s |\n' "$f" "$(fr "$n")"; done
