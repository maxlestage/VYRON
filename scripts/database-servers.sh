#!/bin/sh
# Starts a real PostgreSQL, a real MySQL and a real MariaDB (with Docker)
# for the tests of Database Studio (crates/vyron-db/tests/servers.rs), each
# with a certificate for localhost signed by an authority made on the spot,
# so that the encrypted connections are tested too. The password is drawn
# at random each time; nothing here is kept.
#
#   scripts/database-servers.sh <directory>            what the tests need, as NAME=value lines
#   scripts/database-servers.sh <directory> --stop     stops and removes the servers
#
# In the CI:  scripts/database-servers.sh "$RUNNER_TEMP/databases" >> "$GITHUB_ENV"
# By hand:    export $(scripts/database-servers.sh /tmp/databases) && cargo test -p vyron-db --test servers
set -eu

dir=${1:?usage: scripts/database-servers.sh <directory> [--stop]}
servers="vyron-postgres vyron-mysql vyron-mariadb"

if [ "${2:-}" = "--stop" ]; then
  # shellcheck disable=SC2086
  docker rm -f $servers >/dev/null 2>&1 || true
  exit 0
fi

mkdir -p "$dir"
cd "$dir"
dir=$(pwd)

# The authority, and the certificate of the servers.
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -keyout ca.key -out ca.pem \
  -subj "/CN=VYRON test authority" 2>/dev/null
openssl req -newkey rsa:2048 -nodes -keyout server.key -out server.csr \
  -subj "/CN=localhost" 2>/dev/null
printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\nbasicConstraints=CA:FALSE\n' > server.ext
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 \
  -out server.pem -extfile server.ext 2>/dev/null
# Read by the servers in their containers, which then keep their own copy.
chmod 644 server.key
password=$(openssl rand -hex 16)

# Each server takes its own copy of the key, as the user it runs as.
key() {
  printf 'mkdir -p /tmp/tls && cp /certs/server.key /tmp/tls/ && chown %s /tmp/tls/server.key && chmod 600 /tmp/tls/server.key && exec docker-entrypoint.sh %s' "$1" "$2"
}
tls="--ssl-ca=/certs/ca.pem --ssl-cert=/certs/server.pem --ssl-key=/tmp/tls/server.key"

# shellcheck disable=SC2086
docker rm -f $servers >/dev/null 2>&1 || true
docker run -d --name vyron-postgres -p 55432:5432 -v "$dir:/certs:ro" \
  -e POSTGRES_PASSWORD="$password" -e POSTGRES_DB=vyron --entrypoint sh postgres:19 -c \
  "$(key postgres "postgres -c ssl=on -c ssl_cert_file=/certs/server.pem -c ssl_key_file=/tmp/tls/server.key")" >&2
docker run -d --name vyron-mysql -p 53306:3306 -v "$dir:/certs:ro" \
  -e MYSQL_ROOT_PASSWORD="$password" -e MYSQL_DATABASE=vyron --entrypoint sh mysql:26 -c \
  "$(key mysql "mysqld $tls")" >&2
docker run -d --name vyron-mariadb -p 53307:3306 -v "$dir:/certs:ro" \
  -e MARIADB_ROOT_PASSWORD="$password" -e MARIADB_DATABASE=vyron --entrypoint sh mariadb:13 -c \
  "$(key mysql "mariadbd $tls")" >&2

# Ready when each answers on its network port: while it sets itself up, a
# server only listens on its socket.
ready() {
  case $1 in
    vyron-postgres) docker exec "$1" pg_isready -q -h 127.0.0.1 -d vyron ;;
    vyron-mysql) docker exec "$1" mysql -h 127.0.0.1 -uroot -p"$password" -e "SELECT 1" vyron ;;
    vyron-mariadb) docker exec "$1" mariadb --skip-ssl -h 127.0.0.1 -uroot -p"$password" -e "SELECT 1" vyron ;;
  esac >/dev/null 2>&1
}
for server in $servers; do
  tries=0
  until ready "$server"; do
    tries=$((tries + 1))
    if [ "$tries" -gt 90 ]; then
      echo "$server did not start:" >&2
      docker logs "$server" >&2 || true
      exit 1
    fi
    sleep 2
  done
  echo "$server is ready" >&2
done

echo "VYRON_TEST_SERVERS=required"
echo "VYRON_TEST_CA=$dir/ca.pem"
echo "VYRON_TEST_POSTGRES=postgres://postgres:$password@localhost:55432/vyron"
echo "VYRON_TEST_MYSQL=mysql://root:$password@localhost:53306/vyron"
echo "VYRON_TEST_MARIADB=mariadb://root:$password@localhost:53307/vyron"
