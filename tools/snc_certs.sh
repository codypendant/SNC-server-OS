#!/usr/bin/env bash
# Certificates for port authentication (docs/PORT_AUTHENTICATION_DESIGN.md 5.5).
#
#   snc_certs.sh ca    DIR CLUSTER                         # DIR/ca.key (0600), DIR/ca.pem
#   snc_certs.sh issue DIR ROLE NAME [--days N] [--renew]  # DIR/NAME/{ca.pem,cert.pem,key.pem}
#
# ROLE is member, operator or client. The CA key stays in DIR; give a process
# only DIR/NAME as its --tls-dir. OPENSSL picks the openssl binary.
set -euo pipefail
OPENSSL=${OPENSSL:-openssl}
die() { echo "snc_certs.sh: $*" >&2; exit 2; }
umask 077

cmd=${1:-}; dir=${2:-}
[ -n "$cmd" ] && [ -n "$dir" ] || die "usage: ca DIR CLUSTER | issue DIR ROLE NAME [--days N] [--renew]"

case $cmd in
ca)
  cluster=${3:-}
  [[ $cluster =~ ^[a-z0-9-]{1,63}$ ]] || die "cluster name: [a-z0-9-]{1,63}"
  [ -e "$dir/ca.key" ] && die "$dir/ca.key exists"
  mkdir -p "$dir"
  "$OPENSSL" req -x509 -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -sha256 -days 3650 \
    -subj "/CN=snc $cluster CA" -keyout "$dir/ca.key" -out "$dir/ca.pem" \
    -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign 2>/dev/null
  echo "$cluster" > "$dir/cluster"
  : > "$dir/issued"
  echo "$dir/ca.pem"
  ;;
issue)
  role=${3:-}; name=${4:-}; days=365; renew=0
  shift 4 || die "issue DIR ROLE NAME"
  while [ $# -gt 0 ]; do
    case $1 in
      --days) days=${2:?}; shift 2 ;;
      --renew) renew=1; shift ;;
      *) die "unknown option $1" ;;
    esac
  done
  [ -f "$dir/ca.key" ] || die "$dir/ca.key: no CA here (snc_certs.sh ca first)"
  cluster=$(cat "$dir/cluster")
  [[ $role =~ ^(member|operator|client)$ ]] || die "role: member, operator or client"
  [[ $name =~ ^[a-z0-9._-]{1,63}$ ]] || die "name: [a-z0-9._-]{1,63}"
  [[ $days =~ ^[0-9]+$ ]] && [ "$days" -gt 0 ] || die "--days takes a positive number"
  prev=$(awk -v n="$name" '$2 == n { print $1 }' "$dir/issued")
  if [ -n "$prev" ]; then
    [ "$prev" = "$role" ] || die "$name is already a $prev"
    [ $renew = 1 ] || die "$name is already issued; --renew replaces its key and certificate"
  fi
  out=$dir/$name
  mkdir -p "$out"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  "$OPENSSL" req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -sha256 \
    -subj "/CN=$name" -keyout "$tmp/key.pem" -out "$tmp/req.pem" 2>/dev/null
  printf '%s\n' "basicConstraints=critical,CA:FALSE" "keyUsage=critical,digitalSignature" \
    "extendedKeyUsage=serverAuth,clientAuth" "subjectAltName=URI:snc://$cluster/$role/$name" > "$tmp/ext"
  "$OPENSSL" x509 -req -in "$tmp/req.pem" -CA "$dir/ca.pem" -CAkey "$dir/ca.key" -CAcreateserial \
    -days "$days" -sha256 -extfile "$tmp/ext" -out "$tmp/cert.pem" 2>/dev/null
  install -m 600 "$tmp/key.pem" "$out/key.pem"
  install -m 644 "$tmp/cert.pem" "$out/cert.pem"
  install -m 644 "$dir/ca.pem" "$out/ca.pem"
  [ -n "$prev" ] || echo "$role $name" >> "$dir/issued"
  echo "$out"
  ;;
*) die "unknown command $cmd" ;;
esac
