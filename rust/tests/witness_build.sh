#!/bin/sh
# A build directory for the Python and C++ process tests in which the witnesses whose --id is in IDS run
# the Rust binary and the others the C++ one (no --id: 0).
# Usage: witness_build.sh CXX_BUILD OUT "IDS"
set -eu
cxx=$(realpath "$1") rs=$(realpath "$(dirname "$0")/../target/release/snc_rs_witness")
mkdir -p "$2"
ln -sf "$cxx"/* "$2"/
# The C++ tests look for the witness beside their own binary, links followed.
for t in test_cluster test_migrate; do [ ! -e "$cxx/$t" ] || cp --remove-destination "$cxx/$t" "$2/"; done
rm "$2/snc_witness"
cat > "$2/snc_witness" <<EOF
#!/bin/sh
id=0 prev=
for a; do [ "\$prev" = --id ] && id=\$a; prev=\$a; done
case " $3 " in *" \$id "*) exec "$rs" "\$@" ;; esac
exec "$cxx/snc_witness" "\$@"
EOF
chmod +x "$2/snc_witness"
