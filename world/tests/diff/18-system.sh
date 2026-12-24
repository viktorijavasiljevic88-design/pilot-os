# Programs that start programs through the C library: system(), popen() (posix_spawn), and vfork.
awk 'BEGIN { system("echo from system"); print "then awk goes on" }'
awk 'BEGIN { "echo from a command" | getline line; print "awk read: " line }'
awk 'BEGIN { r = system("exit 3"); print "system gives " r }'
awk 'BEGIN { print "to a command" | "cat"; close("cat"); print "closed" }'
seq 1 6 | xargs -n 2 echo pair
echo one two | xargs /bin/nothing-here; echo "xargs with a missing program gives $?"
find /etc -name passwd -exec echo found {} \;
