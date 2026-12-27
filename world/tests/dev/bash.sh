#!/bin/bash
# bash itself: arrays, process substitution, traps, waiting for jobs.
cat > /tmp/t.bash <<'END'
set -u -o pipefail
declare -A map=([one]=1 [two]=2)
list=(a "b c" d)
echo "${#list[@]} ${list[1]} ${map[two]} ${list[@]:1:2}"
mapfile -t lines < <(printf 'x\ny\nz\n')
echo "lines ${#lines[@]}: ${lines[*]}"
diff <(printf '1\n2\n') <(printf '1\n3\n'); echo "diff gives $?"
printf 'through a pipe\n' | tee >(tr a-z A-Z >/tmp/upper) >/dev/null; sleep 0.2; cat /tmp/upper
[[ "abc-123" =~ ^([a-z]+)-([0-9]+)$ ]] && echo "${BASH_REMATCH[2]} ${BASH_REMATCH[1]}"
false | true; echo "pipefail gives $?"
(exit 3) & p=$!; wait $p; echo "waited for $?"
(sleep 0.1; exit 5) & (sleep 0.4; exit 6) & wait -n; echo "the first gave $?"; wait; echo "all: $?"
trap 'echo "trapped USR1"' USR1; kill -USR1 $$; trap 'echo "bye with $?"' EXIT
read -t 0.1 nothing < <(sleep 1); echo "read with a limit: $(( $? > 128 ))"
coproc UP { while read -r l; do echo "got $l"; done; }
echo word >&"${UP[1]}"; read -r answer <&"${UP[0]}"; echo "$answer"; eval "exec ${UP[1]}>&-"; wait "$UP_PID"
exec 7>/tmp/seven; echo seven >&7; exec 7>&-; cat /tmp/seven
echo "$(< /tmp/seven) $((16#ff)) ${list[-1]^^} $(printf '%05d|%-5s|%x' 42 ab 255)"
umask; type -t cd ls
cd /tmp; pushd / >/dev/null; dirs; popd >/dev/null; echo ~ "$PWD" "$OLDPWD"
for f in /etc/{passwd,group}; do [[ -r $f ]] && echo "$f"; done
set -m; sleep 0.1 & fg >/dev/null; echo "job control: $?"
kill -l 9; exit 4
END
bash /tmp/t.bash; echo "bash gives $?"
printf '#!/usr/bin/env bash\necho "$0 $#: $*"\n' > /tmp/s; chmod +x /tmp/s; /tmp/s a "b c"
bash -c 'echo to stdout > /dev/stdout; echo to stderr > /dev/stderr' 2>&1; ls /dev/fd/ | wc -l; echo in | cat /dev/stdin
rm -f /tmp/t.bash /tmp/s /tmp/upper /tmp/seven
