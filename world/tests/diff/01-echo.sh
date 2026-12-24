# Output and errors come in one stream, and the exit code is the command's.
echo hello
echo to the error stream >&2
printf '%s-%s\n' a b
exit 3
