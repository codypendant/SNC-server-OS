#!/usr/bin/env bash
# Builds the pinned upstream OpenSSL LTS (static) into PREFIX for the C++
# reference (docs/PORT_AUTHENTICATION_DESIGN.md 8). Every run, a cache hit
# included, checks upstream (no newer 3.5 tag, no advisory affecting the pin)
# and verifies the installed libraries against the pin.
set -euo pipefail
VERSION=3.5.10
SHA256=809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
PREFIX=${1:-/opt/openssl-$VERSION}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

latest=$(git ls-remote --tags https://github.com/openssl/openssl "openssl-${VERSION%.*}.*" |
  sed -n 's|.*refs/tags/openssl-\([0-9.]*\)$|\1|p' | sort -V | tail -1)
[[ -n $latest ]] || { echo "build_openssl: no upstream tags read" >&2; exit 1; }
[[ $latest == "$VERSION" ]] || { echo "build_openssl: upstream has $latest, pin is $VERSION: bump it" >&2; exit 1; }
git clone -q --depth 1 https://github.com/openssl/release-metadata "$work/meta"
python3 - "$work/meta/secjson" "$VERSION" <<'EOF'
import glob, json, re, sys
v = lambda s: tuple(int(re.match(r"\d*", x).group() or 0) for x in s.split("."))
pin, hits = v(sys.argv[2]), []
for f in glob.glob(sys.argv[1] + "/*.json"):
    for a in json.load(open(f)).get("containers", {}).get("cna", {}).get("affected", []):
        for r in a.get("versions", []):
            lo, lt, le = r.get("version", ""), r.get("lessThan"), r.get("lessThanOrEqual")
            if r.get("status") != "affected" or not lo[:1].isdigit() or v(lo) > pin:
                continue
            if (pin < v(lt)) if lt else (pin <= v(le)) if le else pin == v(lo):
                hits.append(f.rsplit("/", 1)[1][:-5])
if hits:
    sys.exit("build_openssl: advisories affect %s: %s" % (sys.argv[2], " ".join(sorted(hits))))
EOF
echo "build_openssl: checked $(date -u +%FT%TZ): newest ${VERSION%.*} tag $latest; no advisory affects $VERSION" \
  "(release-metadata $(git -C "$work/meta" log -1 --format='%h %cs'))"

if [[ ! -f $PREFIX/lib/libssl.a ]]; then
  cd "$work"
  curl -fsSLO "https://github.com/openssl/openssl/releases/download/openssl-$VERSION/openssl-$VERSION.tar.gz"
  echo "$SHA256  openssl-$VERSION.tar.gz" | sha256sum -c -
  tar xzf "openssl-$VERSION.tar.gz"
  cd "openssl-$VERSION"
  ./Configure --prefix="$PREFIX" --libdir=lib no-shared no-tests no-docs >/dev/null
  make -j"$(nproc)" >/dev/null
  make install_sw install_ssldirs >/dev/null
  (cd "$PREFIX" && sha256sum lib/libssl.a lib/libcrypto.a bin/openssl > built.sha256)
fi
(cd "$PREFIX" && sha256sum -c --quiet built.sha256)
grep -qa "OpenSSL $VERSION " "$PREFIX/lib/libcrypto.a" || { echo "build_openssl: libcrypto.a is not $VERSION" >&2; exit 1; }
[[ $("$PREFIX/bin/openssl" version) == "OpenSSL $VERSION "* ]] || { echo "build_openssl: bin/openssl is not $VERSION" >&2; exit 1; }
"$PREFIX/bin/openssl" version
