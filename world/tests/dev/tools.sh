#!/bin/bash
# curl, jq and make: a server in the same system, what it answers, and files made from other files.
mkdir -p /tmp/tools; cd /tmp/tools
cat > server.py <<'END'
import http.server, json
class H(http.server.SimpleHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    def answer(self, code, data, kind='application/json'):
        self.send_response(code); self.send_header('content-type', kind); self.send_header('content-length', str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_POST(self):
        body = self.rfile.read(int(self.headers['content-length']))
        self.answer(201, json.dumps({'path': self.path, 'type': self.headers['content-type'], 'agent': self.headers['user-agent'].split('/')[0], 'length': len(body), 'body': body[:40].decode()}).encode())
    do_PUT = do_POST
    def do_GET(self):
        if self.path == '/moved': self.send_response(302); self.send_header('location', '/page.txt'); self.send_header('content-length', '0'); self.end_headers()
        else: super().do_GET()
    def log_message(self, *a): pass
server = http.server.ThreadingHTTPServer(('', 0), H); open('port', 'w').write(str(server.server_port)); server.serve_forever()
END
echo 'a page' > page.txt; seq 1 300000 > numbers
python3 server.py & server=$!
until [ -s port ]; do sleep 0.05; done; at=http://localhost:$(cat port)

echo '-- curl'
curl --version | head -1 | cut -d ' ' -f 1,2
curl -s $at/page.txt; curl -sL $at/moved; curl -s -o /dev/null -w '%{http_code} %{content_type} %{size_download} %{num_redirects}\n' $at/moved
curl -sI $at/page.txt | tr -d '\r' | grep -i -E '^(HTTP|content)'
curl -s -X POST -H 'content-type: application/json' -d '{"a": [1, 2, 3]}' $at/things
echo; curl -s -d a=1 -d 'b=two words' $at/form; echo; curl -s -T numbers $at/upload; echo
curl -s -o copy $at/numbers; cmp numbers copy && echo same
curl -s --parallel -o p1 $at/numbers -o p2 $at/numbers -o p3 $at/page.txt; cmp numbers p1 && cmp numbers p2 && cmp page.txt p3 && echo three at once
curl -sf $at/nothing; echo "not there: $?"; curl -s http://127.0.0.1:1/; echo "nobody listens: $?"; curl -s http://nowhere.test/; echo "no such name: $?"
curl -s file:///tmp/tools/page.txt; curl -s ftp://127.0.0.1:1/; echo "ftp: $?"; curl -s --max-time 0.2 telnet://localhost:$(cat port) < /dev/null; echo "too slow: $?"

echo '-- jq'
echo '{"name": "pilot", "worlds": [{"n": 1, "mb": 64}, {"n": 0, "mb": 1024}], "ok": true, "x": null}' > a.json
jq . a.json; jq -c '.worlds | sort_by(.n)' a.json; jq -r '.worlds[] | "\(.n): \(.mb) MB"' a.json; jq '[.worlds[].mb] | add' a.json; jq -r '.worlds[] | [.n, .mb] | @csv' a.json
jq -n --arg who you --argjson n 3 '{hello: $who, n: ($n + 0.5)}'; echo '"Pilot OS 1"' | jq -c '[test("^P"), gsub("[aeiou]"; "_"), (match("[0-9]+").string | tonumber)]'
seq 1 5 | jq -s 'map(. * .) | {sum: add, most: max}' -c; echo '{"a": 1' | jq . 2>&1; echo "cut off: $?"; echo null | jq -e .; echo "nothing: $?"
curl -s -d x=y $at/json | jq -r .path

echo '-- make'
make --version | head -1
cat > Makefile <<'END'
parts = one.up two.up three.up
all: whole.txt ; @echo done
whole.txt: $(parts) ; cat $^ > $@
%.up: %.low ; tr a-z A-Z < $< > $@
%.low: ; @echo $* > $@
.PRECIOUS: %.low
.PHONY: all clean bad
bad: ; @echo before; exit 3
clean: ; rm -f *.up *.low whole.txt
END
make; cat whole.txt; make; sleep 0.05; echo new > two.low; make; make -n clean; make -s clean; make -j3 > /dev/null; cat whole.txt; make bad; echo "code $?"; make -k nothing 2>&1; echo "code $?"
make -s -j4 -f - <<'END'
all: a b c d ; @echo four at once
a b c d: ; @sleep 0.05
END
kill $server; wait $server 2>/dev/null; echo "the server: $?"
cd /; rm -r /tmp/tools
