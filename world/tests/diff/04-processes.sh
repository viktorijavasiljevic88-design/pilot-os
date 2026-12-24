# Starting programs, waiting for them, exit codes.
/bin/true; echo "true gives $?"
/bin/false; echo "false gives $?"
(exit 7); echo "a subshell gives $?"
sh -c 'exit 9'; echo "sh -c gives $?"
/bin/nothing-here; echo "a missing program gives $?"
x=$(echo captured); echo "got $x"
y=`basename /a/b/c.txt .txt`; echo "got $y"
id -u
