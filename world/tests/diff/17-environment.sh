# What a command knows about where it runs.
echo "home $HOME"
echo "path $PATH"
echo "folder $(pwd)"
export GREETING=hello
sh -c 'echo "the child got $GREETING"'
GREETING=other sh -c 'echo "for one command: $GREETING"'
unset GREETING
sh -c 'echo "now it is: [$GREETING]"'
env | sort
exec echo "the shell was replaced"
