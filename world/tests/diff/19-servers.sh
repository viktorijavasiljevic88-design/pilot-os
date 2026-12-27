# A web server and its clients in one world, on 127.0.0.1 (contract, 8.7).
mkdir -p /tmp/www/deep && cd /tmp/www
echo "hello from a server" > page.txt
echo "deep" > deep/index.html
head -c 300000 /dev/zero | tr '\0' 'x' > big.txt
httpd -f -p 127.0.0.1:18431 -h /tmp/www &
server=$!
for try in 1 2 3 4 5 6 7 8 9; do
    wget -q -O /dev/null http://127.0.0.1:18431/page.txt 2>/dev/null && break
    sleep 0.2
done
wget -q -O - http://127.0.0.1:18431/page.txt
wget -q -O - http://localhost:18431/deep/
wget -q -O - http://localhost:18431/big.txt | md5sum
wget -q -O - http://127.0.0.1:18431/nothing; echo "a page that is not there: $?"
# Six at the same time.
for n in 1 2 3 4 5 6; do wget -q -O got.$n http://127.0.0.1:18431/big.txt & clients="$clients $!"; done
wait $clients
cat got.* | wc -c
# Two servers cannot have one port.
httpd -f -p 127.0.0.1:18431 -h /tmp 2>&1; echo "a second server: $?"
kill $server; wait $server 2>/dev/null; echo "the server has ended: $?"
wget -q -O - http://127.0.0.1:18431/page.txt 2>&1; echo "nobody is there: $?"
# nc: one that waits, and one that comes.
nc -l -p 18432 127.0.0.1 > heard & waits=$!
for try in 1 2 3 4 5 6 7 8 9; do
    echo "through nc" | nc 127.0.0.1 18432 2>/dev/null && break
    sleep 0.2
done
wait $waits; cat heard
cd /; rm -r /tmp/www
