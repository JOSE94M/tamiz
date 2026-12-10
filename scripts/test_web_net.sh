#!/bin/sh
# Prueba el transporte web en un espacio de red propio: direcciones públicas asignadas
# a una interfaz ficticia, sin salida a Internet y sin tocar la red del equipo.
# Necesita Linux con espacios de usuario sin privilegios e iproute2.
set -eu
cd "$(dirname "$0")/.."
bins=$(cargo test --locked --bin tamiz --test web --no-run --message-format=json |
  python3 -c 'import json,sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("executable") and m["profile"]["test"]: print(m["executable"])')
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cat >"$dir/hosts" <<'HOSTS'
127.0.0.1 localhost
93.184.215.14 a.test
8.8.8.8 b.test
10.0.0.1 interno.test
93.184.215.14 mixto.test
10.0.0.1 mixto.test
HOSTS
echo 'hosts: files dns' >"$dir/nsswitch"
echo 'nameserver 8.8.4.4' >"$dir/resolv"
unshare -rnm sh -eu -c '
  mount --bind "$2/hosts" /etc/hosts
  mount --bind "$2/nsswitch" /etc/nsswitch.conf
  mount --bind "$2/resolv" /etc/resolv.conf
  ip link set lo up
  ip link add pub type dummy
  for ip in 93.184.215.14 8.8.8.8 10.0.0.1; do ip addr add "$ip/32" dev pub; done
  ip link set pub up
  ip route add default dev pub
  for bin in $1; do "$bin" --ignored isolated_; done | tee "$2/out"
  [ "$(grep -c "ok. 1 passed" "$2/out")" = 2 ]
' sh "$bins" "$dir"
