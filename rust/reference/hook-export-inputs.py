"""Input-only hook fixtures; warnings and statuses come from production Go."""
import json
from pathlib import Path

def h(value):
    return value.encode().hex() if isinstance(value, str) else value.hex()

scenarios = []
for agent in (False, True):
    for change in ({}, {"approve": True}, {"approve": True, "mutation": "changed"}):
        for home in ("", "unset", "unclean", "prefix", "foreign", "slash"):
            scenarios.append(dict(agent=agent, home=home, **change))
    for writer in ("fail", "partial", "short", "zero", "file", "closed"):
        scenarios += [dict(agent=agent, writer=writer), dict(agent=agent, writer=writer, approve=True, mutation="changed"), dict(agent=agent, writer=writer, approve=True)]
for entry in ("directory", "symlink", "broken", "missing"):
    scenarios.append(dict(entry=entry))
for mutation in ("remove", "oversize", "store-invalid", "store-remove", "store-directory", "store-loop"):
    scenarios.append(dict(approve=True, mutation=mutation, writer="fail"))
scenarios += [dict(no_file=True, writer="fail"), dict(no_file=True, mutation="store-invalid"), dict(relative=True), dict(removed_cwd=True, mutation="store-invalid")]
for path in ("space and 'quotes'", "emoji-🦀/leaf", "tabs\tand\nnewlines", b"raw-\xff\xfe", b"raw-\x80/sub", "app/.hidden/leaf"):
    for agent in (False, True):
        scenarios.append(dict(path=h(path), agent=agent))
scenarios += [dict(start=h("app/sub/../sub/nested")), dict(start=h("app/not-existing/deep")), dict(start=h(b"app/bad\x00/leaf")), dict(content=h(b"\x00\xffinvalid cron\r\n"))]
out = Path("rust/reference/hook-export-inputs.jsonl")
rows = [{"fn": "Scenario", "args": [json.dumps(s, separators=(",", ":"), ensure_ascii=True)]} for s in scenarios]
rows += [{"fn": "Scenario", "args": ["{" ]}, {"fn": "Scenario", "args": ['{"path":"zz"}']}]
out.write_text("".join(json.dumps(r, separators=(",", ":")) + "\n" for r in rows))
print(f"{len(rows)} input-only cases")
