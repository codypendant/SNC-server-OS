#!/bin/sh
# A build directory for the Python process tests in which a server's engine depends on its data directory: of the
# directories beside each other the first one started runs FIRST (cxx or rs), the second the other engine, and so on.
# "turns" gives a directory the other engine at every start. OUT/engines says who ran what. snc_ctl takes turns between
# the two tools at every call.
# Usage: server_build.sh CXX_BUILD OUT FIRST [turns]
set -eu
cxx=$(realpath "$1") rs=$(realpath "${SNC_RS:-$(dirname "$0")/../target/release}")
mkdir -p "$2"
out=$(realpath "$2")
ln -sf "$cxx"/* "$out"/
rm "$out/snc_server" "$out/snc_ctl"
cat > "$out/snc_server" <<EOF
#!/bin/bash
dir= prev=
for a; do [ "\$prev" = --data-dir ] && dir=\$a; prev=\$a; done
n=$([ "$3" = rs ] && echo 1 || echo 0)
if [ -n "\$dir" ]; then
  dir=\$(realpath -m "\$dir")
  exec 9>>"$out/engines"
  flock 9
  mapfile -t seen < <(awk -v p="\${dir%/*}/" 'index(\$2, p) == 1 && \$2 !~ "^" p ".*/" && !s[\$2]++ { print \$2 }' "$out/engines")
  i=0
  while [ \$i -lt \${#seen[@]} ] && [ "\${seen[\$i]}" != "\$dir" ]; do i=\$((i + 1)); done
  n=\$((n + i))
  [ -z "${4-}" ] || n=\$((n + \$(awk -v d="\$dir" '\$2 == d' "$out/engines" | wc -l)))
  echo "\$((n % 2)) \$dir" >&9
  exec 9>&-
fi
[ \$((n % 2)) = 1 ] && exec "$rs/snc_rs_server" "\$@"
exec "$cxx/snc_server" "\$@"
EOF
cat > "$out/snc_ctl" <<EOF
#!/bin/bash
exec 9>>"$out/calls"
flock 9
echo >&9
n=\$(wc -l < "$out/calls")
exec 9>&-
[ \$((n % 2)) = 1 ] && exec "$rs/snc_rs_ctl" "\$@"
exec "$cxx/snc_ctl" "\$@"
EOF
chmod +x "$out/snc_server" "$out/snc_ctl"
