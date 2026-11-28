"""Build fixed, byte-preserving inputs for the genuine Go store adapter."""
import hashlib
import json
import pathlib

out = []

def add(steps, path="state/allowed.json"):
    out.append({"fn": "Scenario", "args": [json.dumps({"path": path, "steps": steps}, ensure_ascii=True, separators=(",", ":"))]})

def step(op, path="", data="", mode=0):
    return dict(op=op, path=path, data=data, mode=mode)

def record(name, content=b"@daily true\n", **extra):
    result = dict(dir="$ROOT/"+name, path="$ROOT/"+name+"/.cronrc", hash=hashlib.sha256(content).hexdigest(), allowed_at="2026-11-25T01:02:03.123456789Z")
    result.update(extra)
    return result

def seed(records):
    return [step("mkdir", "state", mode=0o755), step("text", "state/allowed.json", json.dumps(records, ensure_ascii=True))]

for xdg, home in [("$ROOT/state", ""), ("relative", "$ROOT/home"), ("", "$ROOT/home"), ("", ""), ("../x", "relative")]:
    add([step("env", "XDG_STATE_HOME", xdg), step("env", "HOME", home), step("default")])
add([step("new"), step("path"), step("get", "p"), step("list"), step("all"), step("status", "p"), step("inspect", "p"), step("deny", "p"), step("disk", "state/allowed.json"), step("entries", "state")])
for content in [b"", b"@daily true\n", b"@daily true\r\n", b"\xff\x00\xfe", b"#\xe2\x80\xa8\n", b"x"*(1<<20), b"x"*((1<<20)+1)]:
    add(seed([record("p",content)])+[step("mkdir","p",mode=0o700),step("write","p/.cronrc",content.hex()),step("new"),step("get","p"),step("inspect","p"),step("status","p"),step("all"),step("text","p/.cronrc","changed"),step("inspect","p"),step("remove","p/.cronrc"),step("inspect","p"),step("deny","p"),step("disk","state/allowed.json")])
for records in [[], [record("z"),record("a")], [record("p",hash="first"),record("p",hash="last")], [record("p/"),record("./p"),record("p")], [dict(dir="",path="",hash="")], [record("p",allowed_at="0001-01-01T00:00:00Z")], [record("p",allowed_at="2025-03-04T01:02:03+02:30")], [dict(DIR="$ROOT/p",PATH="<>&\u2028",HASH="x",ALLOWED_AT=None)], [None]]:
    add(seed(records)+[step("new"),step("list"),step("get","p"),step("all"),step("deny","missing"),step("disk","state/allowed.json"),step("deny","p"),step("list")])
for raw in ["null", "[{}]", "[null]", "{}", "[", "", "corrupt json", '[{"dir":4}]', '[{"allowed_at":"bad"}]', '[{"hash":null}]', '[{"hash":"x","hash":null}]', '[{"dir":"p","DIR":"q"}]', '[{"unknown":[1,true,{}]}]', '[] []', '[{"dir":"\\ud800"}]', '[{"dir":"\\udfff"}]', '[{"dir":true,"path":9}]']:
    add([step("mkdir","state",mode=0o755),step("text","state/allowed.json",raw),step("new"),step("list")])
for corrupt in ["{", "[", "{}", "corrupt", '[{"dir":3}]']:
    add(seed([record("p")])+[step("new"),step("text","state/allowed.json",corrupt),step("get","p"),step("list"),step("inspect","p"),step("all"),step("deny","p")])
add(seed([record("p")])+[step("new"),step("remove","state/allowed.json"),step("mkdir","state/allowed.json",mode=0o700),step("list"),step("deny","p"),step("get","p"),step("list"),step("entries","state")])
add(seed([record("p")])+[step("new"),step("remove","state/allowed.json"),step("list"),step("get","p"),step("deny","p"),step("disk","state/allowed.json")])
add(seed([record("p")])+[step("new"),step("replace","state/allowed.json",json.dumps([record("q")]).encode().hex()),step("list"),step("deny","p"),step("disk","state/allowed.json")])
for special in ["directory", "loop", "regular-symlink"]:
    steps=seed([record("p")])+[step("mkdir","p",mode=0o700),step("new")]
    if special=="directory": steps.append(step("mkdir","p/.cronrc",mode=0o700))
    elif special=="loop": steps.append(step("symlink","p/.cronrc",".cronrc"))
    else: steps += [step("text","p/target","@daily true\n"),step("symlink","p/.cronrc","target")]
    add(steps+[step("inspect","p"),step("all")])
for failure in ["parent-file", "lock-dir", "temp-permission", "read-permission"]:
    steps=[step("new")]
    if failure=="parent-file": steps.append(step("text","state","blocked"))
    elif failure=="lock-dir": steps.append(step("mkdir","state/allowed.json.lock",mode=0o700))
    else:
        steps += seed([record("p")])
        if failure=="temp-permission": steps += [step("text","state/allowed.json.lock",""),step("chmod","state",mode=0o500)]
        else: steps += [step("chmod","state/allowed.json",mode=0)]
    add(steps+[step("deny","p"),step("list"),step("chmod","state",mode=0o700)])
add(seed([record("z"),record("a")])+[step("new")]+[step("text","state/"+name,"unowned") for name in ["allowed.json.12.tmp","allowed.json.34.tmp","allowed.json.tmp","allowed.json.abc.tmp","allowed.json..tmp","other.78.tmp"]]+[step("mkdir","state/allowed.json.56.tmp",mode=0o700),step("deny","absent"),step("entries","state"),step("disk","state/allowed.json")])
add([step("mkdir","removed",mode=0o700),step("new"),step("chdir","removed"),step("remove","$ROOT/removed"),step("get","relative"),step("inspect","relative"),step("deny","relative"),step("new")])
add([step("new"),step("get","p\0"),step("inspect","p\0"),step("deny","p\0"),step("disk","state/allowed.json")])
add([step("new"),step("bogus")])

# Preserve the original 58 inputs verbatim; these extend the actual API boundary.
assert len(out) == 58
for content in [b"", b"@daily true\n", b"@daily true\r\n", b"A=one\n# comment\n*/5 * * * * echo yes\n", b"@daily printf '\xff'\n"]:
    add([step("mkdir","p",mode=0o700),step("write","p/.cronrc",content.hex()),step("new"),
         step("allow","p/../p/."),step("list"),step("get","p"),step("schedulable"),
         step("disk","state/allowed.json"),step("new"),step("schedulable"),
         step("text","p/.cronrc","@hourly echo changed\n"),step("schedulable"),
         step("allow","p"),step("schedulable"),step("deny","p"),step("schedulable")])
for invalid in ["bad", "@invalid true\n", "*/0 * * * * true\n", "@daily echo\rno\n", "@daily x\0y\n"]:
    add([step("mkdir","p",mode=0o700),step("text","p/.cronrc",invalid),step("new"),
         step("allow","p"),step("list"),step("schedulable"),step("entries","state")])
for path in ["missing", "p\nq", "p\rq", "p\0q"]:
    add([step("new"),step("allow",path),step("list"),step("schedulable")])
for failure in ["parent-file", "lock-dir", "nonregular", "loop", "oversized"]:
    steps=[step("mkdir","p",mode=0o700),step("text","p/.cronrc","@daily true\n"),step("new")]
    if failure == "parent-file": steps += [step("text","state","blocked")]
    elif failure == "lock-dir": steps += [step("mkdir","state/allowed.json.lock",mode=0o700)]
    elif failure == "nonregular": steps += [step("remove","p/.cronrc"),step("mkdir","p/.cronrc",mode=0o700)]
    elif failure == "loop": steps += [step("remove","p/.cronrc"),step("symlink","p/.cronrc",".cronrc")]
    else: steps += [step("text","p/.cronrc","x"*((1<<20)+1))]
    add(steps+[step("allow","p"),step("list"),step("schedulable")])
for name, content in [("p",b"@daily true\n"),("p/",b"@daily true\n"),("./p",b"@daily true\n"),
                      ("p\nq",b"@daily true\n"),("p\rq",b"@daily true\n"),("p",b"bad\n"),
                      ("p",b"@daily x\0y\n"),("p",b"x"*((1<<20)+1))]:
    add(seed([record(name,content)])+[step("mkdir",name,mode=0o700),step("write",name+"/.cronrc",content.hex()),
        step("new"),step("schedulable")])
for special in ["orphan", "directory", "loop", "mismatch", "foreign-path"]:
    rec=record("p")
    if special == "foreign-path": rec["path"]="$ROOT/display-path/recorded.cronrc"
    steps=seed([rec])+[step("mkdir","p",mode=0o700)]
    if special == "directory": steps += [step("mkdir","p/.cronrc",mode=0o700)]
    elif special == "loop": steps += [step("symlink","p/.cronrc",".cronrc")]
    elif special != "orphan": steps += [step("text","p/.cronrc","changed" if special == "mismatch" else "@daily true\n")]
    add(steps+[step("new"),step("schedulable")])
add([step("new"),step("schedulable"),step("mkdir","state",mode=0o700),
     step("text","state/allowed.json","{"),step("schedulable")])
add([step("allow","p"),step("schedulable")])
out.append({"fn": "Scenario", "args": ["{"]})
pathlib.Path("rust/reference/store-inputs.jsonl").write_text("".join(json.dumps(case,ensure_ascii=True,separators=(",", ":"))+"\n" for case in out))
print(json.dumps({"cases":len(out)}))
