"""Extend the retained initial boundary corpus without replacing any observation."""
import json
from pathlib import Path

path = Path("rust/reference/dashboard-native-inputs.jsonl")
initial = path.read_text().splitlines()[:75]
rows = [json.loads(line) for line in initial]

def add(request):
    spec = {"content": "@daily echo hi\n", "requests": [request]}
    rows.append({"fn": "Scenario", "args": [json.dumps(spec, separators=(",", ":"))]})

for method in ("GET", "HEAD", "POST"):
    for headers in (
        {"Range": "bytes=0-8"}, {"Range": "bytes=-12"},
        {"Range": "items=0-1"}, {"Range": "bytes=999999999-"},
        {"Range": "bytes=8-2"}, {"Range": "bytes=-0"},
        {"Range": "bytes=9223372036854775808-"},
        {"Range": "bytes=0-9223372036854775808"}, {"Range": "bytes=--0"},
        {"Range": "bytes=0-1", "If-Range": '"different"'},
        {"If-Match": '"different"'}, {"If-Match": "*"},
        {"If-None-Match": "*"}, {"If-None-Match": '"different", *'},
        {"If-Modified-Since": "Sun, 06 Nov 1994 08:49:37 GMT"},
    ):
        add({"method": method, "path": "/", "headers": headers})
for path_value in ("/chunk-xqnqd3y6.js/", "/THIRD_PARTY_NOTICES.txt/", "/%69ndex.html", "/missing/index.html"):
    add({"method": "GET", "path": path_value})
for body in ('{"DIR":false}', '{"content":{}}', '{"revision":[]}', '{"status":3}',
             '{"dir":2,"dir":"/tmp"}', '{"unknown":[[[]]],"dir":"relative"}',
             '{"dir":"\\ud800"}', '{"dir":null}', '00', '1.', '1e', '[}',
             '{"dir":"a"} garbage', '{}{}', '{"dir":"\\q"}'):
    add({"method": "PUT", "path": "/api/document", "body": body, "token": "valid"})
rows.append({"fn": "Scenario", "args": ["{"]})
path.write_text("".join(json.dumps(row) + "\n" for row in rows))
print(len(rows))
