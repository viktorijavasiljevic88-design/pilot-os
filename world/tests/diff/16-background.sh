# Commands in the background, and waiting for them.
(sleep 0.3; echo slow) &
(sleep 0.1; echo fast) &
wait
echo both are done
sleep 0.2 &
first=$!
true &
wait $first; echo "the sleeper gives $?"
sh -c 'exit 5' &
wait $!; echo "the other gives $?"
{ echo to the pipe; sleep 0.1; echo later; } | cat
echo x | (cat; echo in a subshell)
