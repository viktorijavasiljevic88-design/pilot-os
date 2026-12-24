# Pipes between programs.
echo abc | tr a-c A-C
seq 1 20 | sort -rn | head -3
printf 'b\na\nc\n' | sort | while read line; do echo "<$line>"; done
yes | head -5 | wc -l
echo first; { echo x; echo y; } | cat -n
