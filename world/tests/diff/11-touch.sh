# Times of files: touch sets them, tar keeps them.
touch /tmp/touched
echo "touch gives $?"
[ -f /tmp/touched ] && echo "the file is there"
touch -d "2020-02-03 04:05:06" /tmp/touched
stat -c '%Y %n' /tmp/touched
mkdir /tmp/out
tar cf - -C /tmp touched | tar xf - -C /tmp/out
stat -c '%Y %n' /tmp/out/touched
touch -r /tmp/touched /tmp/other
stat -c '%Y %n' /tmp/other
[ /tmp/touched -ot /root/shell-test.sh ] && echo "older than the first files"
touch -c /tmp/not-there; echo "touch -c gives $?"; ls /tmp
