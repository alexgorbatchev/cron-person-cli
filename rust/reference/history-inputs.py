"""Generate reproducible data inputs; every expected result is recorded from Go."""
import base64
import json
from pathlib import Path

rows = []
b64 = lambda data: base64.b64encode(data if isinstance(data, bytes) else data.encode()).decode()
for name in ['success', 'failed', 'signal', 'spawn', 'reject', 'truncated', 'interleave', 'partial', 'bytes']:
    rows.append(dict(fn='Scenario', args=[name]))
for directory, command in [(b'', b''), (b'/srv/a', b'echo hi'), (b'a\0b', b'c'), (b'a', b'b\0c'), (b'/\xff\xe2\x82', b'\0\xfe'), ('/路径/é', 'printf 👩‍💻')]:
    rows.append(dict(fn='TaskIDBytes', args=[b64(directory), b64(command)]))
for path in ['', 'allowed.json', '/x/allowed.json', '/x/../y/', '//x///y/../allowed.json', '.', '..', '../a/../b', '/', 'a//b///', 'a/../..', b'/\xff/file']:
    rows.append(dict(fn='StoreDirBytes', args=[b64(path)]))
documents = [b'{}', b'null', b'{"id":"a","id":null,"ID":"b"}', b'{"warnings":[null,"<>&\\u2028","x"],"truncated":true}',
    b'{"dir":"\xff\xe2\x82","command":"\\ud800x\\udc00\\ud83d\\ude00"}',
    b'{"status":"custom","trigger":"custom","exit_code":-1,"error":"x"}',
    b'{"exit_code":9223372036854775807}', b'{"exit_code":9223372036854775808}',
    b'{"started_at":"2026-01-02T03:04:05.123456789Z","finished_at":"2026-01-02T04:04:06.123456789+01:00"}',
    b'{"started_at":"0001-01-01T00:00:00Z","finished_at":"9999-12-31T23:59:59Z"}',
    b'{"started_at":"9999-12-31T23:59:59Z","finished_at":"0000-01-01T00:00:00Z"}',
    b'{"unknown":1e9999}', b'{"started_at":null,"finished_at":null}',
    b'', b'{', b'[]', b'1', b'true', b'"x"', b'{} x', b'{"x":}', b'{"id":true}', b'{"trigger":false}', b'{"status":3}',
    b'{"warnings":4}', b'{"warnings":[true]}', b'{"truncated":1}', b'{"exit_code":1.2}', b'{"started_at":3}',
    b'{"started_at":"no"}', b'{"started_at":"2026-01-02T03:04:60Z"}', b'{"started_at":"2026-01-02T3:04:05Z"}',
    b'{"started_at":"2026-01-02T03:04:05,123Z"}', b'{"started_at":"2026-01-02T03:04:05+24:00"}',
    b'{"started_at":"2026-01-02T03:04:05+01:60"}', b'{"started_at":"2026-01-02T03:04:05.123456789999Z"}',
    b'{"id":null,"warnings":null,"truncated":null}', b'{"exit_code":2,"exit_code":null}',
    b'{"warnings":["a"],"warnings":["b"]}', b'{"x":true,}', b'{"x":truX}', b'{"x":01}',
    b'{"id":"\\q"}', b'{"id":"\\u00xx"}', b'{"id":"\n"}', b'{"id":"a" "x":2}']
# Characterize malformed metadata with actual Go diagnostics across all scanner states.
for valid in [b'{"x":true}',b'{"x":false}',b'{"x":null}',b'{"x":-12.3e+45}',b'{"x":[0,1,{"a":"\\u1234\\n"}]}']:
    documents.extend(valid[:i] for i in range(len(valid)))
    for i in range(len(valid)):
        for byte in [0,9,32,34,39,44,45,46,48,58,65,91,92,93,101,123,125,255]:
            documents.append(valid[:i]+bytes([byte])+valid[i+1:])
documents.extend([b'{"x":'+b'['*depth+b'0'+b']'*depth+b'}' for depth in [127,128,9999,10000]])
documents.extend([b'{ "x" : [ ] }',b'{ "x" : { } }',b'{"x":[{},[],[ 1, 2.0e-3, false, true, null]]}'])
documents.extend([b'{"id":"\\b\\f\\n\\r\\t\\u0000\\u001f\\\\\\\""}',b'{"\\u017ftatu\\u017f":"succeeded","exit_code":null}',b'{"started_at":"2026-01-01T00:00:00\\u005a"}'])
for doc in dict.fromkeys(documents):
    for function in ['DecodeRun', 'DurationRun']:
        rows.append(dict(fn=function, args=[b64(doc)]))
Path(__file__).with_name('history-inputs.jsonl').write_text(''.join(json.dumps(row, ensure_ascii=False)+'\n' for row in rows))
