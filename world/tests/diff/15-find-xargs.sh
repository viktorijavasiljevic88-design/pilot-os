# Walking the tree and running programs over what is found.
mkdir -p /tmp/f/x/y /tmp/f/z && cd /tmp/f
for n in 1 2 3 4 5 6; do echo $n > x/file$n.txt; done
echo deep > x/y/deep.log
find . -name '*.txt' | sort
find . -type d | sort
find . -name '*.txt' | sort | xargs cat | tr '\n' ' '; echo
find x -type f | wc -l
ls -R . | head -20
du -a x | sort -k2 | awk '{print $2}'
cp -r x z/copy
diff -r x z/copy && echo the copy is the same
rm -rf x
ls
