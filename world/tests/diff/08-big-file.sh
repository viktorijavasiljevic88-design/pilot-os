# A file of many pages, written, measured and summed.
dd if=/dev/zero of=/tmp/zeros bs=1024 count=300 2> /dev/null
wc -c /tmp/zeros
md5sum /tmp/zeros
i=0; while [ $i -lt 2000 ]; do echo "line $i of a longer file"; i=$((i + 1)); done > /tmp/lines
wc -l /tmp/lines
sha256sum /tmp/lines
tail -n 2 /tmp/lines
dd if=/tmp/lines of=/tmp/part bs=1000 skip=3 count=2 2> /dev/null
md5sum /tmp/part
