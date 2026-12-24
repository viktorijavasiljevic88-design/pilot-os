# Input and output by file number.
echo a > /tmp/r.txt
echo b >> /tmp/r.txt
cat < /tmp/r.txt
cat /tmp/not-there; echo "cat of a missing file gives $?"
exec 3> /tmp/three.txt
echo through three >&3
exec 3>&-
cat /tmp/three.txt
wc -c < /tmp/r.txt
read first < /tmp/r.txt; echo "read $first"
echo "to nowhere" > /dev/null
head -c 16 /dev/zero | od -An -tx1
