# The usual tools for text.
cd /tmp
i=0; while [ $i -lt 300 ]; do echo "$((i % 7)) item$((i * 37 % 100)) $i"; i=$((i + 1)); done > data
wc data
sort -k2 data | head -4
sort -n -k3 -r data | tail -2
cut -d' ' -f1 data | sort | uniq -c
grep -c 'item1' data
grep -n 'item99' data
sed -n '5,7p' data
sed 's/item/thing/; s/ /:/g' data | tail -3
awk '{ sum += $3; n[$1]++ } END { print sum; for (k in n) total += n[k]; print total }' data
tr 'a-z' 'A-Z' < data | head -2
head -c 100 data | od -c | head -3
tail -c 20 data
expr 6 \* 7
printf '%05d|%-6s|%x\n' 42 ab 255
basename /a/b/c.txt; dirname /a/b/c.txt
