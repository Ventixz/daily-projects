#!/usr/bin/env bash
# End-to-end check: build the real binary, start it, drive it with curl.
set -euo pipefail
cd "$(dirname "$0")/.."
go build -o bin/taskserver .
port=$((20000 + RANDOM % 20000))
./bin/taskserver -addr "127.0.0.1:$port" 2>bin/e2e.log &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
base="http://127.0.0.1:$port"
for _ in $(seq 50); do curl -s -o /dev/null "$base/task/" && break; sleep 0.1; done

pass=0
check() { # name, expected, actual
  if [[ "$2" == "$3" ]]; then pass=$((pass+1)); else echo "FAIL $1: want [$2] got [$3]"; exit 1; fi
}
json='Content-Type: application/json'

check "create" '{"id":1}' "$(curl -s -H "$json" -d '{"text":"ship it","tags":["work"],"due":"2026-12-18T01:00:00+05:00"}' $base/task/)"
check "create w/o slash via 308" '201' "$(curl -s -L -o /dev/null -w '%{http_code}' -H "$json" -d '{"text":"follow","tags":["a/b"],"due":"2026-12-20T00:00:00Z"}' $base/task)"
check "get" '{"id":1,"text":"ship it","tags":["work"],"due":"2026-12-18T01:00:00+05:00"}' "$(curl -s $base/task/1/)"
check "due day in task's offset" '[1]' "$(curl -s $base/due/2026/12/18/ | grep -o '"id":[0-9]*' | cut -d: -f2 | paste -sd, | sed 's/.*/[&]/')"
check "tag with escaped slash" '2' "$(curl -s $base/tag/a%2Fb/ | grep -o '"id":[0-9]*' | cut -d: -f2)"
check "405 Allow" 'Allow: GET, HEAD, DELETE' "$(curl -s -D - -o /dev/null -X PUT $base/task/1/ | grep -i '^allow' | tr -d '\r')"
check "bad date" '400' "$(curl -s -o /dev/null -w '%{http_code}' $base/due/2026/02/30/)"
check "json 404" '{"error":"no such resource"}' "$(curl -s $base/nope/)"
check "415" '415' "$(curl -s -o /dev/null -w '%{http_code}' -d 'text=a' $base/task/)"
check "delete" '204' "$(curl -s -o /dev/null -w '%{http_code}' -X DELETE $base/task/1/)"
check "gone" '404' "$(curl -s -o /dev/null -w '%{http_code}' $base/task/1/)"
check "logged 404" '1' "$(grep -c 'GET "/nope/" 404' bin/e2e.log)"

kill -TERM $pid; wait $pid || true
check "graceful shutdown" '1' "$(grep -c 'shutting down' bin/e2e.log)"
echo "e2e: $pass checks passed"
