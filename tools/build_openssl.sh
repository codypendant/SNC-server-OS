#!/usr/bin/env bash
# Builds the pinned upstream OpenSSL LTS (static) into PREFIX for the C++
# reference (docs/PORT_AUTHENTICATION_DESIGN.md 8). Every run, a cache hit
# included, checks upstream (no newer 3.5 tag, no advisory affecting the pin)
# and verifies the installed libraries against the pin.
set -euo pipefail
VERSION=3.5.10
SHA256=809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
WAIVED='CVE-2026-120664 2027-02-09 8f8b6a7e33f90fdac5c9b9e7f8cfd4657fbc5b529c88bfe014205802111463a4 RFC 3779 cost needs a verify callback that accepts errors; tls.cpp verify() accepts none
CVE-2026-95690 2027-02-09 58b801de7094b1e92bb0d0dfb9efa1e27194b44282f89e359261c1dd48536514 DTLS only; SNC speaks TLS 1.3 only
CVE-2026-72896 2027-02-09 ee75ff4e6f3831fecc7b3240937053820af33424740d913421d5ccca1f8b5b5e direct EVP use of CCM, key before parameters; SNC uses no EVP cipher, TLS is not affected
CVE-2026-107495 2027-02-09 8bed4ae15d770e00ac54f1f0f2f0121a3f35360afd903405ebe692719302833d direct EVP use of CCM, AAD in several calls; SNC uses no EVP cipher, TLS is not affected
CVE-2026-133887 2027-02-09 9e9915ea9d7ec93772cd060ae19c12709fd7b6c539febf0852f7171f6d1e8464 RSA X9.31 padding only; SNC never selects it
CVE-2026-136763 2027-02-09 187ce0c498a979d73c526d0162de0ef9031b0fb8caa5d831e0aa528b5f5ae5dc GOST key exchange on TLS 1.2 or earlier; SNC speaks TLS 1.3 only'

# Fails unless the CVE JSON in $1 is usable and none of it covers version $2, except a WAIVED ID on or before its
# expiry (date $3, default today) whose file still has the recorded sha256.
advisories() {
python3 - "$1" "$2" "${3:-$(date -u +%F)}" "$WAIVED" <<'EOF'
import glob, hashlib, json, re, sys
v = lambda s: tuple(int(re.match(r"\d*", x).group() or 0) for x in s.split("."))
pin, hits, ranges, line = v(sys.argv[2]), [], 0, 0
waived = {w.split()[0]: w.split()[1:3] for w in sys.argv[4].splitlines()}
files = glob.glob(sys.argv[1] + "/CVE-*.json")
for f in files:
    for a in json.load(open(f)).get("containers", {}).get("cna", {}).get("affected", []):
        for r in a.get("versions", []):
            ranges += 1
            line += r.get("version", "").startswith(sys.argv[2].rsplit(".", 1)[0] + ".")
            lo, lt, le = r.get("version", ""), r.get("lessThan"), r.get("lessThanOrEqual")
            if r.get("status") != "affected" or not lo[:1].isdigit() or v(lo) > pin:
                continue
            if (pin < v(lt)) if lt else (pin <= v(le)) if le else pin == v(lo):
                hits.append(f.rsplit("/", 1)[1][:-5])
if len(files) < 100 or ranges < len(files) or not line:
    sys.exit("build_openssl: advisory metadata unusable: %d files, %d version ranges, %d for this release line"
             % (len(files), ranges, line))
for h in [h for h in hits if h in waived and sys.argv[3] <= waived[h][0]]:
    if hashlib.sha256(open("%s/%s.json" % (sys.argv[1], h), "rb").read()).hexdigest() != waived[h][1]:
        print("build_openssl: %s changed since it was waived" % h, file=sys.stderr)
        continue
    hits.remove(h)
    print("build_openssl: %s waived until %s" % (h, waived[h][0]))
if hits:
    sys.exit("build_openssl: advisories affect %s: %s" % (sys.argv[2], " ".join(sorted(hits))))
EOF
}
if [[ ${1:-} == --advisories ]]; then advisories "$2" "$3" "${4:-}"; exit; fi
PREFIX=${1:-/opt/openssl-$VERSION}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

latest=$(git ls-remote --tags https://github.com/openssl/openssl "openssl-${VERSION%.*}.*" |
  sed -n 's|.*refs/tags/openssl-\([0-9.]*\)$|\1|p' | sort -V | tail -1)
[[ -n $latest ]] || { echo "build_openssl: no upstream tags read" >&2; exit 1; }
[[ $latest == "$VERSION" ]] || { echo "build_openssl: upstream has $latest, pin is $VERSION: bump it" >&2; exit 1; }
git clone -q --depth 1 https://github.com/openssl/release-metadata "$work/meta"
advisories "$work/meta/secjson" "$VERSION"
echo "build_openssl: checked $(date -u +%FT%TZ): newest ${VERSION%.*} tag $latest; no unwaived advisory affects $VERSION" \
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
