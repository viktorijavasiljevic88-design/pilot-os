# Times of files: touch sets them.
touch /tmp/touched
echo "touch gives $?"
[ -f /tmp/touched ] && echo "the file is there"
