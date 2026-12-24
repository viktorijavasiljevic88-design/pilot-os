# Making, copying, moving and removing files, folders and links.
set -e
mkdir -p /tmp/w/a/b
cd /tmp/w
echo one > a/one.txt
echo two >> a/one.txt
cp a/one.txt a/b/copy.txt
mv a/b/copy.txt a/b/moved.txt
ln -s one.txt a/link
readlink a/link
cat a/link
chmod 600 a/one.txt
mkdir empty
rmdir empty
echo gone > gone.txt
rm gone.txt
[ -e gone.txt ] || echo "gone.txt is gone"
[ -d a/b ] && echo "a/b is a folder"
[ -L a/link ] && echo "a/link is a link"
ls a a/b
