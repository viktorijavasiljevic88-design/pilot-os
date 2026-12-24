# A script that is started as a program, with words, and one that is read in.
mkdir -p /tmp/s && cd /tmp/s
printf '#!/bin/sh\necho "script got $# words: $*"\nexit 4\n' > run.sh
chmod +x run.sh
./run.sh one "two words" three
echo "the script gives $?"
printf 'value=from-the-other-file\n' > vars.sh
. ./vars.sh
echo $value
cat <<END
a here document with $value
END
printf '#!/bin/busybox sh\necho through busybox\n' > bb.sh; chmod 755 bb.sh; ./bb.sh
printf 'no first line\n' > plain; chmod +x plain; ./plain; echo "a file that is no program gives $?"
