#!/usr/bin/env bash
# Builds the pinned upstream OpenSSL LTS (static) into PREFIX for the C++
# reference (docs/PORT_AUTHENTICATION_DESIGN.md 8). Before bumping, check
# https://openssl-library.org/source/ and the advisories for a newer patch.
set -euo pipefail
VERSION=3.5.10
SHA256=809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
PREFIX=${1:-/opt/openssl-$VERSION}
if [[ -f $PREFIX/lib/libssl.a || -f $PREFIX/lib64/libssl.a ]]; then echo "$PREFIX: already built"; exit 0; fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -fsSLO "https://github.com/openssl/openssl/releases/download/openssl-$VERSION/openssl-$VERSION.tar.gz"
echo "$SHA256  openssl-$VERSION.tar.gz" | sha256sum -c -
tar xzf "openssl-$VERSION.tar.gz"
cd "openssl-$VERSION"
./Configure --prefix="$PREFIX" --libdir=lib no-shared no-tests no-docs >/dev/null
make -j"$(nproc)" >/dev/null
make install_sw install_ssldirs >/dev/null
"$PREFIX/bin/openssl" version
