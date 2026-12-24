# Signals: a trap, a signal to oneself, a child that is ended.
trap 'echo caught TERM' TERM
kill -TERM $$
echo after the trap
sleep 20 &
sleep 0.3
kill $!
wait $!
echo "the ended child gives $?"
trap - TERM
sh -c 'kill -KILL $$; echo not reached'
echo "the killed shell gives $?"
