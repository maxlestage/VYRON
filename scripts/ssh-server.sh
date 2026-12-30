#!/bin/sh
# Starts a real SSH server, the sshd of this computer, for the tests of the
# projects on another computer (crates/vyron-ssh/tests/server.rs). It listens
# to this computer alone, for the account that starts it, with keys made on
# the spot: nothing here is kept, and the settings of the person are not read.
#
#   scripts/ssh-server.sh <directory>            what the tests need, as NAME=value lines
#   scripts/ssh-server.sh <directory> --stop     stops the server
#
# In the CI:  scripts/ssh-server.sh "$RUNNER_TEMP/ssh" >> "$GITHUB_ENV"
# By hand:    export $(scripts/ssh-server.sh /tmp/ssh) && cargo test -p vyron-ssh --test server
set -eu

dir=${1:?usage: scripts/ssh-server.sh <directory> [--stop]}

if [ "${2:-}" = "--stop" ]; then
  if [ -f "$dir/sshd.pid" ]; then
    kill "$(cat "$dir/sshd.pid")" 2>/dev/null || true
    rm -f "$dir/sshd.pid"
  fi
  exit 0
fi

sshd=$(command -v sshd || echo /usr/sbin/sshd)
[ -x "$sshd" ] || { echo "no sshd here" >&2; exit 1; }

mkdir -p "$dir"
chmod 700 "$dir"
cd "$dir"
dir=$(pwd)
if [ -f sshd.pid ]; then
  echo "a server runs there already: stop it first, with --stop" >&2
  exit 1
fi
port=${VYRON_SSH_PORT:-12222}
user=$(id -un)

# The key of the server, another one it does not have, and those of three
# people: one it knows, one it knows whose key has a phrase, a stranger.
rm -f host host.pub other other.pub known_key known_key.pub phrase_key phrase_key.pub stranger stranger.pub
for key in host other known_key stranger; do
  ssh-keygen -q -t ed25519 -N "" -C "$key" -f "$key"
done
phrase="a phrase of the tests"
ssh-keygen -q -t ed25519 -N "$phrase" -C phrase_key -f phrase_key
cat known_key.pub phrase_key.pub > authorized
chmod 600 authorized

cat > sshd_config <<EOF
ListenAddress 127.0.0.1
Port $port
HostKey "$dir/host"
AuthorizedKeysFile "$dir/authorized"
PidFile "$dir/sshd.pid"
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
PermitRootLogin prohibit-password
StrictModes no
MaxStartups 100
Subsystem sftp internal-sftp
EOF

# An address of this computer is written with its port.
printf '[127.0.0.1]:%s %s\n' "$port" "$(cut -d' ' -f1,2 host.pub)" > known_hosts
printf '[127.0.0.1]:%s %s\n' "$port" "$(cut -d' ' -f1,2 other.pub)" > wrong_hosts
: > no_hosts

# One name for each case. These settings also ask for what VYRON must refuse:
# a command here, a door opened to the other side.
{
  for name in lab stranger phrase; do
    case $name in
      lab) key=known_key ;;
      stranger) key=stranger ;;
      phrase) key=phrase_key ;;
    esac
    printf 'Host %s\n  IdentityFile "%s/%s"\n  UserKnownHostsFile "%s/known_hosts"\n' "$name" "$dir" "$key" "$dir"
  done
  for name in unknown wrong; do
    case $name in
      unknown) hosts=no_hosts ;;
      wrong) hosts=wrong_hosts ;;
    esac
    printf 'Host %s\n  IdentityFile "%s/known_key"\n  UserKnownHostsFile "%s/%s"\n' "$name" "$dir" "$dir" "$hosts"
  done
  cat <<EOF
Host *
  HostName 127.0.0.1
  Port $port
  User $user
  IdentitiesOnly yes
  IdentityAgent none
  GlobalKnownHostsFile /dev/null
  StrictHostKeyChecking ask
  PermitLocalCommand yes
  LocalCommand touch "$dir/a-command-ran-here"
  RemoteCommand touch "$dir/a-command-ran-there"
  RequestTTY yes
EOF
} > config

# It wants this folder, that only its own service makes.
if [ "$(id -u)" = 0 ]; then
  mkdir -p /run/sshd
fi
# Since OpenSSH 9.8, who fails is kept out for a while: the tests fail on
# purpose, all from one address. An older sshd does not know this word.
if "$sshd" -T -f "$dir/sshd_config" -o "PerSourcePenalties no" >/dev/null 2>&1; then
  echo "PerSourcePenalties no" >> sshd_config
fi
"$sshd" -t -f "$dir/sshd_config" >&2
"$sshd" -f "$dir/sshd_config" -E "$dir/sshd.log"
tries=0
until [ -f sshd.pid ] && ssh-keyscan -p "$port" 127.0.0.1 >/dev/null 2>&1; do
  tries=$((tries + 1))
  if [ "$tries" -gt 50 ]; then
    echo "sshd did not start:" >&2
    cat sshd.log >&2 || true
    exit 1
  fi
  sleep 0.2
done
echo "sshd is ready" >&2

echo "VYRON_TEST_SSH=$dir"
