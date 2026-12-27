#!/bin/bash
# The usual commands: GNU, procps, lsof and others. No line may hold a time, a process number, a size of the system or
# the name of this script: W04 starts it in another way than process.py.
export TZ=UTC; umask 022; rm -rf /tmp/gnu; mkdir -p /tmp/gnu/a/b; cd /tmp/gnu

echo '-- files'
printf 'one\ntwo\nthree\n' > a/x.txt; echo 'ç and ë' > 'a/b/with space.md'; ln -s ../a/x.txt a/link; touch -d '2026-01-02 03:04:05' a/x.txt; chmod 640 a/x.txt
ls -l --time-style=long-iso a/x.txt; ls -1 --color=always a | od -c | tail -3; ls -R a; ls a | cat; ls 'a/b'; ls --quoting-style=shell a/b; ls -d nothing; echo "ls: $?"
cp -a a copy && diff -r a copy && stat -c '%n %a %s %F' copy/x.txt copy/link copy/b; stat -c %Y copy/x.txt; cp -r --reflink=auto a third; cp -u a/x.txt third; mv -v third fourth; mv -n a/x.txt copy; ls a copy
install -D -m 755 a/b/'with space.md' deep/er/tool; stat -c %a deep/er/tool; realpath --relative-to=a copy/x.txt; readlink -f a/link; basename -s .txt a/x.txt; dirname a/b/c; mktemp -u XXXX | wc -c
truncate -s 1M big; du -b big; du -h --apparent-size big; dd if=/dev/zero of=big bs=4k count=3 conv=notrunc status=none; stat -c '%s' big; split -b 300K big part.; ls part.*; cat part.* | cmp - big && echo joined; shred -u big; ls big 2>&1
tree --noreport -F a copy | cat; rmdir a/b; echo "rmdir: $?"; rm -rv fourth | sort; ln -f a/x.txt hard; stat -c %h hard; test a/x.txt -ef hard && echo same file; df --output=target /tmp/gnu | tail -1; sync; nohup echo still here 2>/dev/null

echo '-- text'
seq 1 12 | paste -sd+ | sed 's/+/ + /g'; seq -w 8 11 | tac | nl -ba | expand; printf 'b 2\na 10\nc 1\n' | sort -k2,2n | awk '{s += $2; print NR, $1, s}'; printf '1.10\n1.9\n1.2\n' | sort -V | paste -s; printf '1K\n3M\n2K\n' | sort -rh | paste -s
printf 'x\nx\ny\n' | uniq -c; echo 'a:b:c' | cut -d: -f2-; echo hello | tr a-y b-z; printf 'k v\n' | join - <(echo 'k w'); printf '1\n2\n3\n' | comm -12 - <(printf '2\n3\n4\n'); fold -w 5 <<< 'abcdefgh'; echo 'ç' | wc -cm; numfmt --to=iec 1048576 1500; column -t <<< $'a bb\nccc d'; rev <<< abc
grep -oP '(?<=t)\w+' a/x.txt; grep -rn --include='*.txt' two . | sort; grep -c . a/x.txt; grep -q zzz a/x.txt; echo "grep: $?"; echo 'x1' | grep -E '^[a-z][0-9]$'; sed -n '2{p;q}' a/x.txt; sed -i.old 's/two/TWO/' a/x.txt; diff a/x.txt.old a/x.txt; sed -E 's/(.)(.)/\2\1/' a/x.txt | head -1
awk -F: 'BEGIN {OFS = "-"} $1 == "root" {print $1, $3, length($0)}' /etc/passwd; gawk 'BEGIN {print toupper("ok"), strftime("%F", 0), gensub(/a(.)/, "<\\1>", "g", "abac"); printf "%5.2f|%-4s|%x\n", 3.14159, "ab", 255}'
date -u -d '2026-12-27 10:00 +2 days' '+%F %R %A'; date -u -d @86400 +%c; cal 2>/dev/null | wc -l | grep -c .; od -An -tx1 <<< hi; hexdump -C <<< hi; base64 <<< hello | base64 -d; md5sum < a/x.txt; sha256sum a/x.txt | cut -c1-16; cksum < a/x.txt; b2sum < a/x.txt | cut -c1-16; factor 360; expr 7 \* 6; printf '%q\n' 'a b'
rg -n --no-heading -i two . | sort; rg --files | sort; rg -c 'o' a/x.txt; cat > p.diff <<'END'
--- a/x.txt
+++ b/x.txt
@@ -1,3 +1,3 @@
-one
+ONE
 TWO
 three
END
patch -p1 -d a < p.diff > /dev/null 2>&1; echo "patch: $?"; (cd /tmp/gnu; patch -p0 a/x.txt p.diff); head -1 a/x.txt; diff -u a/x.txt.old a/x.txt | tail -n +3; diff3 -m a/x.txt a/x.txt.old copy/x.txt | head -4; cmp a/x.txt a/x.txt.old

echo '-- finding'
find . -type f -name '*.txt' -printf '%f %s %m\n' | sort; find . -name '*.md' -exec basename {} \; ; find . -type f -print0 | sort -z | xargs -0 -n 2 echo | sed -n 1,3p; find . -maxdepth 1 -type d | sort; find . -empty | wc -l; find a -newer copy/x.txt -type f | sort; seq 6 | xargs -P 3 -I{} sh -c 'exit 0' && echo all three; echo a b c | xargs -n1 echo -

echo '-- archives'
tar czf t.tgz a copy; tar tzf t.tgz | sort | head -3; mkdir out; tar xzf t.tgz -C out; diff -r a out/a && echo tar; tar cf - a | tar xf - -C out --transform 's/^a/z/'; ls out; tar cJf t.txz a && tar xJOf t.txz a/x.txt | head -1; tar cjf t.tbz a && tar tjf t.tbz | wc -l
zip -qr t.zip a -x '*.old'; unzip -Z1 t.zip | sort; unzip -qo t.zip -d un; diff -r a un/a; gzip -k9 a/x.txt; zcat a/x.txt.gz | head -1; zgrep -c three a/x.txt.gz; gunzip -t a/x.txt.gz && echo whole; xz -k a/x.txt; xzcat a/x.txt.xz | tail -1; bzip2 -k a/x.txt; bzcat a/x.txt.bz2 | wc -l
file a/x.txt t.tgz t.zip /usr/bin/ldd | sed 's/, .*//'; file -b --mime-type t.tgz a/x.txt

echo '-- processes'
sleep 30 & one=$!; sleep 31 & two=$!; ps -o ppid= -p $one | grep -qx " *$$" && echo mine; ps -o comm=,args=,stat=,ni= -p $one,$two; ps aux | grep -c '[s]leep 3'; pgrep -P $$ -x sleep | wc -l; pgrep -fa 'sleep 3[01]' | cut -d' ' -f2- | sort
kill -0 $one && echo there; kill -STOP $one; sleep 0.05; ps -o stat= -p $one; kill -CONT $one; sleep 0.05; ps -o stat= -p $one; pkill -f 'sleep 3[1]'; wait $two; echo "pkill: $?"; kill $one; wait $one; echo "kill: $?"
nohup sh -c 'sleep 0.1; echo late > late' > /dev/null 2>&1 & wait; cat late; timeout 0.1 sleep 5; echo "timeout: $?"; { timeout -s KILL 0.1 sleep 5; } 2> /dev/null; echo "killed: $?"; nice -n 5 nice; (flock 9; echo locked) 9> lock; flock -n lock echo free; { time -p true; } 2>&1 | wc -l; env -i A=1 env; env -u HOME sh -c 'echo ${HOME-none}'; stdbuf -oL echo line; echo x | tee t1 t2 | cat; cat t1 t2; yes | head -2; tty; id -un; whoami; printenv HOME; pwdx $$ | cut -d' ' -f2; A=1 B='two words' sleep 3 & sleep 0.2; tr '\0' '\n' < /proc/$!/environ | grep -E '^(A|B)='; kill $!; ls -l /proc/$$/task | tail -n +2 | wc -l; tail -1 /proc/$$/cgroup; ps -o comm= -p $$ | cmp - /proc/$$/comm && echo same name
top -bn1 -p $$ | grep -c "^ *$$ "; vmstat | wc -l; free | awk 'NR == 2 {print ($2 > $3)}'; uptime | grep -c load; pmap $$ | tail -1 | grep -c total; pstree $$ | grep -c pstree; killall -q nobody-has-this-name; echo "killall: $?"; watch -v | cut -d' ' -f1
python3 -c '
import os, threading, time
def until_told():
    while not os.path.exists("go"): time.sleep(0.02)
one = threading.Thread(target=until_told); two = threading.Thread(target=time.sleep, args=(60,), daemon=True)
one.start(); two.start(); open("ready", "w").close(); one.join(); open("gone", "w").close(); time.sleep(60)' & many=$!
until [ -e ready ]; do sleep 0.05; done; ls /proc/$many/task | wc -l; ps -o nlwp=,comm= -p $many; ps -L -o comm= -p $many | uniq -c
touch go; until [ -e gone ]; do sleep 0.05; done; sleep 0.1; ls /proc/$many/task | wc -l; ps -o nlwp= -p $many; kill $many; wait $many; echo "threads: $?"

echo '-- sockets'
python3 -c '
import socket, time
a = socket.create_server(("127.0.0.1", 0)); b = socket.create_connection(a.getsockname()); c, _ = a.accept(); c.send(b"12345")
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); u.bind(("127.0.0.1", 0)); x = socket.socket(socket.AF_UNIX); x.bind("/tmp/gnu/sock"); x.listen()
open("ports", "w").write(f"{a.getsockname()[1]} {b.getsockname()[1]} {u.getsockname()[1]}\n"); time.sleep(60)' & server=$!
until [ -s ports ]; do sleep 0.05; done; read tcp from udp < ports
names() { sed "/udp\|UDP/s/\b$udp\b/PORT/g; s/\b$tcp\b/TO/g; s/\b$from\b/FROM/g; s/\b$server\b/PID/g; s/  */ /g"; }
netstat -tanp 2>/dev/null | names | grep PID | sort; netstat -uanp 2>/dev/null | names | grep PID; netstat -lx | grep -c /tmp/gnu/sock
lsof -nP -a -p $server -i | names | awk 'NR > 1 {print $1, $4, $5, $NF, /ESTABLISHED/}'; lsof -t -i :$tcp -sTCP:LISTEN | names; fuser $tcp/tcp 2>/dev/null | names; ss -tlnp 2>/dev/null | names | grep PID | awk '{print $1, $4}'
ls -l /proc/$server/fd | grep -c 'socket:\['; { fuser -k $tcp/tcp > /dev/null; wait $server; echo "fuser: $?"; } 2> /dev/null; netstat -tan | grep -c ":$tcp "

echo '-- others'
perl -e 'my %h = (a => 1, b => 2); print join(",", map { "$_=$h{$_}" } sort keys %h), "\n"; printf "%s\n", "a.b" =~ /^(\w)\./ ? $1 : "no";'; perl -pi -e 's/three/3/' a/x.txt; tail -1 a/x.txt; perl -ne 'print if /ONE/' a/x.txt; perl -MList::Util=sum -e 'print sum(1..4), "\n"'
sqlite3 t.db 'create table t(a, b); insert into t values (1, "x"), (2, "y"); select count(*), max(b) from t;' ; sqlite3 -header -csv t.db 'select * from t where a > 1'; echo '.tables' | sqlite3 t.db
openssl rand -hex 16 | wc -c; echo -n abc | openssl dgst -sha256 | cut -d' ' -f2 | cut -c1-16; echo secret | openssl enc -aes-256-cbc -pbkdf2 -pass pass:x | openssl enc -d -aes-256-cbc -pbkdf2 -pass pass:x
openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 2 -subj /CN=localhost 2>/dev/null; openssl x509 -in cert.pem -noout -subject; grep -c 'PRIVATE KEY' key.pem
getent hosts localhost | cut -d' ' -f1; getent passwd root; getconf LONG_BIT PAGESIZE 2>/dev/null | head -1; getconf PAGESIZE; ldd /usr/bin/true | sed 's/ (.*//' | grep -v vdso | head -1; less a/x.txt | head -1; TERM=xterm tput setaf 1 | od -An -c; sh -c 'command -v ls echo; type cd'; readlink -f /bin/sh /usr/bin/awk; /bin/ls -d /tmp/gnu
cd /; rm -r /tmp/gnu
