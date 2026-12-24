# Packing and unpacking: tar and gzip.
mkdir -p /tmp/src/deep/er && cd /tmp
echo alpha > src/a.txt
seq 1 5000 > src/deep/numbers
ln -s ../a.txt src/deep/link
chmod 750 src/deep/er
tar cf src.tar src
tar tf src.tar | sort
gzip -c src.tar > src.tar.gz
gunzip -c src.tar.gz | tar tf - | wc -l
rm src.tar
mkdir out && cd out
tar xzf ../src.tar.gz
cat src/a.txt; readlink src/deep/link; wc -l < src/deep/numbers
cmp src/deep/numbers ../src/deep/numbers && echo the numbers are the same
# The archive holds the times of the files, which are not the same on two computers.
rm ../src.tar.gz
