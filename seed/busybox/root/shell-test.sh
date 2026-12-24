set -e
W=/tmp/t; rm -rf $W; mkdir -p $W/a/b; cd $W
i=0; while [ $i -lt 200 ]; do echo "line $i $((i*i))"; i=$((i+1)); done > a/n.txt
sort -rn -k3 a/n.txt | head -3 | awk '{s+=$3} END {print "top", s}'
sed 's/line/row/' a/n.txt | grep -c 'row 1'
tar cf - a | gzip -n | gunzip | tar tf - | sort
ln -s n.txt a/l; readlink a/l; cp a/n.txt a/b/c; mv a/b/c a/b/d; md5sum a/b/d | cut -c1-8
(sleep 0.2; echo late > late) & wait $!; cat late
seq 1 20 | xargs -n 5 echo | tail -1
trap 'echo caught' TERM; kill -TERM $$; echo after
v=before; (v=child; echo $v); echo $v
sh -c 'exit 7' || echo code $?
{ echo x; echo y; } | while read l; do printf '<%s>' "$l"; done; echo
rm -r a/b; [ -e a/b ] || echo gone
