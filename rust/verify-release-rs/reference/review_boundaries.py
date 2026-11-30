"""Additional review boundaries. Inputs only; every expected reply comes from Go."""
from __future__ import annotations
import base64
import contextlib
import copy
import gzip
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import socketserver
import ssl
import struct
import threading
import time


def generate_cases(q):
    result = []
    base = copy.deepcopy(q["http_cases"]()[0])
    run_path, jobs_path = list(base["routes"])
    def workflow(name, body, path=run_path, **extra):
        case = copy.deepcopy(base)
        case.update(id="review-" + name, observe_headers=True, **extra)
        case["routes"][path] = {"body": q["encoded"](body)}
        result.append(case)
    for name, data in [
        ("json-raw-outside", b'\xff'), ("json-bad-literal", b'trux'),
        ("json-bad-escape", b'{"x":"\\q"}'), ("json-bad-key", b'{x:1}'),
        ("json-unpaired-high", b'{"workflow_runs":[],"x":"\\ud800"}'),
        ("json-unpaired-low", b'{"workflow_runs":[],"x":"\\udc00"}'),
        ("json-raw-string", b'{"workflow_runs":[],"x":"\xff\xe2\x82"}'),
        ("json-known-raw-string", b'{"workflow_runs":[{"head_branch":"\xff\xe2\x82"}]}'),
        ("json-invalid-key", b'{"workflow_runs":[],"\xff":"value"}'),
        ("json-valid-surrogates", b'{"workflow_runs":[],"x":"\\ud800\\udc00"}'),
        ("json-first-value", b'{"workflow_runs":[]}\xff'),
        ("runs-nonarray", b'{"workflow_runs":{}}'),
        ("runs-element", b'{"workflow_runs":[false]}'),
        ("runs-scalar", b'{"workflow_runs":[{"head_branch":true}]}'),
        ("runs-id-exponent", b'{"workflow_runs":[{"id":1e0}]}'),
        ("jobs-element", b'{"jobs":[true]}'),
        ("jobs-field", b'{"jobs":[{"name":true}]}'),
        ("saved-error-custom-time", b'{"jobs":[{"name":true,"started_at":"bad"}]}'),
        ("repeated-array-state", b'{"jobs":[{"name":"verify","conclusion":"success"}],"jobs":[{"started_at":null}]}'),
        ("time-raw-invalid-byte", b'{"jobs":[{"started_at":"\xff"}]}'),
        ("time-unescaped", b'{"jobs":[{"started_at":"2026-01-01T00:00:00\\u005a"}]}'),
    ]:
        workflow(name, data, jobs_path if name.startswith(("jobs-", "saved-", "repeated-", "time-")) else run_path)
    for index, timestamp in enumerate([
        "2026-13-01T00:00:00Z", "2026-02-29T00:00:00Z", "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z", "2026-01-01T00:00:60Z", "2026-01-01T00:00:00+25:61",
        "2026-01-01T00:00:00Ztail", "2026-01-01T0:00:00,123456789123+24:60",
        "2026-01-01T00:00:00x25:61", "2026-01-01T00:00:00+25:xx",
    ]):
        workflow("time-boundary-" + str(index), json.dumps({"jobs": [{"started_at": timestamp}]}).encode(), jobs_path)
    for zone in ("UTC", "America/Los_Angeles"):
        case = copy.deepcopy(base)
        case.update(id="review-local-" + zone.replace("/", "-"), environment={"TZ": zone}, observe_headers=True)
        jobs = case["routes"][jobs_path]["json"]["jobs"]
        jobs[0]["completed_at"] = "2026-11-30T02:00:00-08:00"
        jobs[1]["started_at"] = "2026-11-30T01:00:00-08:00"
        result.append(case)
    for name, text in [
        ("unknown-duplicates", "unknown: one\nunknown: two\n"),
        ("nested-duplicate", "project_name: p\nbuilds:\n- binary: one\n  binary: two\n"),
        ("multiple-duplicates", "x: 1\nx: 2\nx: 3\n"),
        ("flow-duplicates", "{project_name: p, builds: [{binary: a, binary: b}]}"),
        ("raw-scalars", "project_name: 0x10\nbuilds: [{binary: TRUE, goos: [01, false, null]}]\n"),
        ("alias", "project_name: &p demo\nbuilds: [{binary: *p}]\n"),
        ("merge", "defaults: &d {binary: demo, goos: [linux]}\nproject_name: p\nbuilds: [{<<: *d}]\n"),
        ("quoted-merge-key", "project_name: p\nbuilds: [{'<<': {binary: ignored}, binary: demo}]\n"),
        ("binary-scalar", "project_name: !!binary ZGVtbw==\nbuilds: [{binary: demo}]\n"),
        ("invalid-alias", "project_name: *unknown\nbuilds: [{}]\n"),
        ("ignored-nested-duplicates", "project_name: p\nbuilds: [{}]\nunknown: {x: 1, x: 2}\n"),
        ("root-bool", "true\n"), ("root-number", "0x10\n"),
        ("build-scalar", "project_name: p\nbuilds: [true]\n"),
    ]:
        result.append({"id": "review-yaml-" + name, "input": {"op": "config", "text": text}})
    for field, values in [(4, [0,3]), (5,[0,3]), (6,[0,2,7])]:
        for value in values:
            data = bytearray(q["native"]("linux", "amd64")[:16])
            data[field] = value
            result.append({"id": f"review-elf-ident-{field}-{value}", "input": {"op":"native", "data":q["encoded"](data), "os":"linux", "arch":"amd64", "version":q["VERSION"]}})
    for value in (2,7):
        data=bytearray(q["native"]("linux","amd64"));data[20:24]=value.to_bytes(4,"little")
        result.append({"id":f"review-elf-version-{value}","input":{"op":"native","data":q["encoded"](data),"os":"linux","arch":"amd64","version":q["VERSION"]}})
    for index, token in enumerate([b"token \t", b"\tinside\ttoken\t", b" \t", b"raw\xff \t", b"bad\r\n"]):
        case = copy.deepcopy(base)
        case.update(id=f"review-token-{index}", observe_headers=True, observe_wire=True)
        case["input"]["raw_token"] = q["encoded"](token)
        result.append(case)
    gzip_good = gzip.compress(b'payload', mtime=0)
    bad_crc=bytearray(gzip_good);bad_crc[-8]^=1
    for name, response in [
        ("truncated", {"body":q["encoded"](b"partial"),"declared_length":99}),
        ("headers-timeout", {"body":"","header_delay":0.8}),
        ("body-timeout", {"declared_length":20,"chunks":[{"body":q["encoded"](b"partial")},{"body":q["encoded"](b"late"),"delay":0.8}]}),
        ("gzip-header", {"body":q["encoded"](b"0123456789invalid"),"headers":{"Content-Encoding":"gzip"}}),
        ("gzip-crc", {"body":q["encoded"](bad_crc),"headers":{"Content-Encoding":"gzip"}}),
        ("gzip-truncated", {"body":q["encoded"](gzip_good[:-4]),"headers":{"Content-Encoding":"gzip"}}),
        ("malformed-status", {"raw_response":q["encoded"](b"THIS IS NOT HTTP\r\n\r\n")}),
    ]:
        result.append({"id":"review-http-"+name,"input":{"op":"http-read","timeout_ms":300},"routes":{"/":response},"observe_headers":True})
    for name, no in [
        ("forward",""),("bare-apex","api.verifier.test"),("leading-dot-apex",".api.verifier.test"),
        ("star-apex","*.api.verifier.test"),("port-match","api.verifier.test:<port>"),
        ("port-miss","api.verifier.test:1"),("cgi-bypass","*"),
    ]:
        case=copy.deepcopy(base)
        case.update(id="review-proxy-"+name, api_host=True, observe_headers=True, observe_wire=True,
                    environment={"HTTP_PROXY":"<proxy>","NO_PROXY":no})
        case["input"]["fixture_production"]=True
        if name=="cgi-bypass":case["environment"]["REQUEST_METHOD"]="GET"
        result.append(case)
    for scheme in ("socks5", "socks5h"):
        case=copy.deepcopy(base)
        case.update(id="review-proxy-"+scheme,api_host=True,observe_headers=True,observe_wire=True,proxy_mode="socks",proxy_scheme=scheme,environment={"HTTP_PROXY":"<proxy>"})
        case["input"]["fixture_production"]=True
        result.append(case)
    case=copy.deepcopy(base)
    case.update(id="review-proxy-connect-rejected",api_host=True,api_scheme="https",observe_headers=True,
                environment={"HTTPS_PROXY":"<proxy>"})
    case["input"]["fixture_production"]=True
    result.append(case)
    result.append({"id":"review-tls-plaintext-peer","input":{"op":"http-read","timeout_ms":300},
                   "routes":{},"api_scheme":"https","observe_headers":True})
    result.append({"id":"review-connect-refused","input":{"op":"http-read","api":"<refused>","timeout_ms":300},
                   "network_route":"refused","observe_headers":True})
    deep = b"[" * 9_998 + b"0" + b"]" * 9_998
    workflow("fatal-then-deep-member", b'{"jobs":[{"started_at":"bad"}],"ignored":' + deep + b'}', jobs_path)
    workflow("fatal-then-deep-element", b'{"jobs":[{"started_at":"bad"},' + deep + b']}', jobs_path)
    ids=[case["id"] for case in result]
    if len(ids)!=len(set(ids)) or set(ids)&{c["id"] for c in q["cases"]()}:
        raise ValueError("review IDs must be unique and separate from retained corpus")
    return result


def cases(_q):
    """Frozen raw bytes: hosted recording must not regenerate these inputs."""
    path = Path(__file__).resolve().parents[1] / "tests/review_boundaries.inputs.jsonl"
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


@contextlib.contextmanager
def socks_server(api, *, script=None):
    requests=[]
    fixture_errors=[]
    backend=("127.0.0.1",int(api.rsplit(":",1)[1]))
    def exact(connection,count):
        data=b""
        while len(data)<count:
            chunk=connection.recv(count-len(data))
            if not chunk:raise EOFError("SOCKS fixture peer closed")
            data+=chunk
        return data
    class Handler(socketserver.BaseRequestHandler):
        def handle(self):
            connection=self.request
            connection.settimeout(2)
            try:
                header=exact(connection,2);methods=exact(connection,header[1])
                record={"greeting":base64.b64encode(header+methods).decode()}
                requests.append(record)
                if script is not None:
                    record["client_peer"] = f"{self.client_address[0]}:{self.client_address[1]}"
                def reply(phase, default):
                    data = default if script is None else base64.b64decode(script.get(phase, base64.b64encode(default).decode()))
                    if script is not None:
                        time.sleep(script.get(phase + "_delay", 0))
                        record[phase + "_reply"] = base64.b64encode(data).decode()
                    connection.sendall(data)
                    return script is not None and script.get(phase + "_close", False)
                method=2 if 2 in methods else 0
                if reply("greeting", bytes([5,method])):return
                if method==2:
                    auth=exact(connection,2);user=exact(connection,auth[1]);length=exact(connection,1);password=exact(connection,length[0])
                    record["authentication"]=base64.b64encode(auth+user+length+password).decode()
                    if reply("authentication", b"\x01\x00"):return
                request=exact(connection,4)
                if request[3]==3:
                    length=exact(connection,1);host=exact(connection,length[0]);address=length+host
                elif request[3] in (1,4):
                    address=exact(connection,4 if request[3]==1 else 16)
                else:raise ValueError("unsupported fixture address type")
                port=exact(connection,2)
                record["connect"]=base64.b64encode(request+address+port).decode()
                if reply("connect", b"\x05\x00\x00\x01\x7f\x00\x00\x01\x00\x00"):return
                with socket.create_connection(backend,timeout=2) as upstream:
                    deadline=time.monotonic()+3
                    while time.monotonic()<deadline:
                        ready,_,_=select.select([connection,upstream],[],[],0.1)
                        for source in ready:
                            data=source.recv(65536)
                            if not data:return
                            (upstream if source is connection else connection).sendall(data)
            except (EOFError,ConnectionError,TimeoutError):
                pass
    class Server(socketserver.ThreadingTCPServer):
        allow_reuse_address=True
        daemon_threads=False
        def handle_error(self, request, client_address):
            if script is None:
                return super().handle_error(request, client_address)
            fixture_errors.append(repr(__import__("sys").exc_info()[1]))
    with Server(("127.0.0.1",0),Handler) as server:
        thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
        try:
            yield f"socks5://u%ff:p%ff@127.0.0.1:{server.server_address[1]}",requests
        finally:
            server.shutdown();thread.join(timeout=5)
            if thread.is_alive():raise RuntimeError("SOCKS fixture did not terminate")
            if script is not None:
                server.server_close()
                if fixture_errors:
                    raise RuntimeError("SOCKS fixture failures: " + repr(fixture_errors))


def record(output, build, candidate, q):
    output.mkdir(parents=True,exist_ok=False)
    corpus=cases(q)
    def write(name,rows):
        (output/name).write_text("".join(json.dumps(row,ensure_ascii=True,sort_keys=True,separators=(",",":"))+"\n" for row in rows),encoding="utf-8")
    write("inputs.jsonl",corpus)
    environment=dict(build.get("environment", os.environ))
    for key in ("HTTP_PROXY","http_proxy","HTTPS_PROXY","https_proxy","NO_PROXY","no_proxy","ALL_PROXY","all_proxy","REQUEST_METHOD","TZ"):
        environment.pop(key,None)
    environment["TZ"]="UTC"
    outputs=[]
    for label,command in [("original-1",[build["binary"]]),("original-2",[build["binary"]]),("candidate",candidate)]:
        observed=[]
        for case in corpus:
            observed.extend(q["invoke"](command,[case],base_environment=environment,evidence=output/(label+"-"+case["id"])))
            write(label+".jsonl",observed)
        outputs.append(observed)
    unstable=[case["id"] for case,a,b in zip(corpus,outputs[0],outputs[1],strict=True) if a!=b]
    differences=[case["id"] for case,a,b in zip(corpus,outputs[0],outputs[2],strict=True) if a!=b]
    summary={"cases":len(corpus),"differences":differences,"unstable_originals":unstable,"ordering_waivers":[]}
    (output/"diff.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8")
    input_path=Path(__file__).resolve().parents[1]/"tests/review_boundaries.inputs.jsonl"
    provenance={"go":build["receipt"],"generator_sha256":hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),"inputs_sha256":hashlib.sha256(input_path.read_bytes()).hexdigest()}
    (output/"provenance.json").write_text(json.dumps(provenance,indent=2)+"\n",encoding="utf-8")
    return summary


def network_cases(q, *, tls_fixture=None):
    """Additional inputs only. Never appended to either frozen corpus."""
    result = []
    def raw(name, data):
        result.append({"id": "network-" + name,
                       "input": {"op": "http-read", "timeout_ms": 300},
                       "routes": {"/": {"raw_response": q["encoded"](data)}},
                       "observe_headers": True, "observe_network": True})
    for name, data in [
        ("empty-response", b""),
        ("status-no-space", b"garbage\r\n\r\n"),
        ("status-short", b"HTTP/1.1 20 OK\r\n\r\n"),
        ("status-before-version", b"THIS IS NOT HTTP\r\n\r\n"),
        ("status-version", b"HTTX/1.1 200 OK\r\n\r\n"),
        ("partial-status", b"HTTP/1.1 2"),
        ("header-colon", b"HTTP/1.1 200 OK\r\nbroken\r\n\r\n"),
        ("header-key", b"HTTP/1.1 200 OK\r\nbad\x00key: value\r\n\r\n"),
        ("header-value", b"HTTP/1.1 200 OK\r\nX-Key: bad\x01value\r\n\r\n"),
        ("header-initial-fold", b"HTTP/1.1 200 OK\r\n bad\r\n\r\n"),
        ("length-conflict", b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nx"),
        ("length-empty", b"HTTP/1.1 200 OK\r\nContent-Length:\r\n\r\n"),
        ("length-negative", b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n"),
        ("length-overflow", b"HTTP/1.1 200 OK\r\nContent-Length: 9223372036854775808\r\n\r\n"),
        ("encoding-unsupported", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: identity\r\n\r\n"),
        ("encoding-multiple", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n"),
        ("partial-fixed-body", b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\npartial"),
        ("chunk-invalid-size", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nz\r\n"),
        ("chunk-partial-body", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\npartial"),
        ("chunk-bare-lf", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\nx\r\n0\r\n\r\n"),
        ("chunk-bad-cr", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\rx\n"),
        ("chunk-bad-terminator", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nxXX"),
        ("chunk-overflow", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10000000000000000\r\n"),
        ("chunk-trailer-eof", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n0\r\n"),
        # Acceptance boundaries are retained too, rather than silently
        # narrowing Go's parser to whatever Hyper happens to accept.
        ("accepted-fold", b"HTTP/1.1 200 OK\r\nX-Key: first\r\n second\r\nContent-Length: 1\r\n\r\nx"),
        ("accepted-space-key", b"HTTP/1.1 200 OK\r\nX-Key : value\r\nContent-Length: 1\r\n\r\nx"),
    ]:
        raw(name, data)
    good = gzip.compress(b"payload", mtime=0)
    bad_crc = bytearray(good); bad_crc[-8] ^= 1
    bad_deflate = bytes.fromhex("1f8b0800000000000003") + b"\x07" + bytes(8)
    for name, body in [
        ("gzip-short-header", b"short"), ("gzip-invalid-header", b"0123456789invalid"),
        ("gzip-crc", bytes(bad_crc)), ("gzip-truncated", good[:-4]),
        ("gzip-corrupt-deflate", bad_deflate), ("gzip-multistream", good + good),
    ]:
        raw(name, b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: " +
            str(len(body)).encode() + b"\r\n\r\n" + body)
    for name, response in [
        ("headers-deadline", {"header_delay": 0.8}),
        ("body-deadline", {"declared_length": 20, "chunks": [
            {"body": q["encoded"](b"partial")}, {"body": q["encoded"](b"late"), "delay": 0.8}]}),
    ]:
        result.append({"id": "network-" + name, "input": {"op": "http-read", "timeout_ms": 300},
                       "routes": {"/": response}, "observe_headers": True, "observe_network": True})
    result.append({"id": "network-tls-handshake-deadline",
                   "input": {"op": "http-read", "timeout_ms": 12000},
                   "routes": {}, "network_route": "tls-stall",
                   "observe_headers": True, "observe_network": True})
    for scheme in ("http", "socks5", "socks5h"):
        result.append({"id": "network-proxy-refused-" + scheme,
                       "input": {"op": "http-read", "api": "http://api.verifier.test:80",
                                 "fixture_production": True, "timeout_ms": 300},
                       "environment": {"HTTP_PROXY": "<refused-proxy>"},
                       "network_route": "refused", "proxy_refused_scheme": scheme,
                       "observe_headers": True, "observe_network": True})
    for name, script in [
        ("greeting-eof", {"greeting": "", "greeting_close": True}),
        ("greeting-partial", {"greeting": q["encoded"](b"\x05"), "greeting_close": True}),
        ("greeting-version", {"greeting": q["encoded"](b"\x04\x00"), "greeting_close": True}),
        ("greeting-method", {"greeting": q["encoded"](b"\x05\xff"), "greeting_close": True}),
        ("authentication-rejected", {"authentication": q["encoded"](b"\x01\x01"), "authentication_close": True}),
        ("authentication-partial", {"authentication": q["encoded"](b"\x01"), "authentication_close": True}),
        ("connect-refused", {"connect": q["encoded"](b"\x05\x05\x00\x01"), "connect_close": True}),
        ("connect-partial", {"connect": q["encoded"](b"\x05\x00"), "connect_close": True}),
        ("connect-version", {"connect": q["encoded"](b"\x04\x00\x00\x01"), "connect_close": True}),
        ("connect-reserved", {"connect": q["encoded"](b"\x05\x00\x01\x01"), "connect_close": True}),
        ("connect-address", {"connect": q["encoded"](b"\x05\x00\x00\xff"), "connect_close": True}),
        ("greeting-deadline", {"greeting_delay": 0.8}),
    ]:
        result.append({"id": "network-socks-" + name,
                       "input": {"op": "http-read", "fixture_production": True, "timeout_ms": 300},
                       "routes": {}, "api_host": True, "proxy_mode": "socks", "socks_script": script,
                       "environment": {"HTTP_PROXY": "<proxy>"},
                       "observe_headers": True, "observe_network": True})
    for name, response in [
        ("rejected", b"HTTP/1.1 407 source reason\r\n\r\n"),
        ("raw-reason", b"HTTP/1.1 407 raw-\xff\r\n\r\n"),
        ("empty-reason", b"HTTP/1.1 407\r\n\r\n"),
        ("malformed", b"THIS IS NOT HTTP\r\n\r\n"),
        ("empty", b""), ("partial", b"HTTP/1.1 2"),
    ]:
        result.append({"id": "network-connect-" + name,
                       "input": {"op": "http-read", "fixture_production": True, "timeout_ms": 300},
                       "routes": {"__connect_response": q["encoded"](response)},
                       "api_host": True, "api_scheme": "https",
                       "environment": {"HTTPS_PROXY": "<proxy>"},
                       "observe_headers": True, "observe_network": True})
    if tls_fixture is not None:
        # The caller supplies owned credentials; no certificate/key download,
        # trust-store mutation or certificate generation occurs here.
        for name, trust in [("trusted", True), ("untrusted", False)]:
            result.append({"id": "network-tls-" + name,
                           "input": {"op": "http-read", "timeout_ms": 300},
                           "routes": {"/": {"body": q["encoded"](b"payload")}},
                           "tls_fixture": dict(tls_fixture),
                           "environment": {"SSL_CERT_FILE": str(tls_fixture["ca_file"]) if trust else str(tls_fixture["untrusted_ca_file"]),
                                           "SSL_CERT_DIR": ""},
                           "observe_headers": True, "observe_network": True})
    ids = [case["id"] for case in result]
    if len(ids) != len(set(ids)) or set(ids) & {case["id"] for case in q["cases"]() + cases(q)}:
        raise ValueError("network inputs overlap a retained corpus")
    return result


def tls_context(fixture):
    """Owned TLS listener; verification is left enabled in both clients."""
    for key in ("cert_file", "key_file", "ca_file", "untrusted_ca_file"):
        if not Path(fixture[key]).is_file():
            raise ValueError("missing hosted TLS fixture path: " + key)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(fixture["cert_file"], fixture["key_file"])
    return context


@contextlib.contextmanager
def tls_stall_server():
    """Accept actual ClientHello bytes and leave the TLS handshake unanswered."""
    requests, wire, errors = [], [], []
    active = set()
    lock = threading.Lock()
    class Handler(socketserver.BaseRequestHandler):
        def handle(self):
            self.request.settimeout(12)
            with lock:
                active.add(self.request)
            requests.append({"client_peer": f"{self.client_address[0]}:{self.client_address[1]}"})
            data = bytearray()
            try:
                while chunk := self.request.recv(min(4096, 65537 - len(data))):
                    data.extend(chunk)
                    if len(data) > 65536:
                        raise ValueError("TLS fixture input exceeds 64 KiB")
            except (ConnectionError, TimeoutError):
                pass
            except Exception as error:
                errors.append(repr(error))
            finally:
                wire.append({"received_base64": base64.b64encode(data).decode()})
                with lock:
                    active.discard(self.request)
    class Server(socketserver.ThreadingTCPServer):
        daemon_threads = False
        def handle_error(self, request, client_address):
            errors.append(repr(__import__("sys").exc_info()[1]))
    server = Server(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"https://127.0.0.1:{server.server_address[1]}", requests, wire
    finally:
        server.shutdown()
        with lock:
            for connection in active:
                try:
                    connection.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
        server.server_close()
        thread.join(timeout=5)
        if thread.is_alive():
            raise RuntimeError("TLS stall fixture did not terminate")
        if errors:
            raise RuntimeError("TLS stall fixture failures: " + repr(errors))


@contextlib.contextmanager
def dns_server(*, rcode=3, address=None):
    """Bounded owned UDP fixture for a future explicit resolver hook.

    The current Go/Rust probes cannot select this nameserver. Starting it alone
    does not qualify a DNS case; callers must wire both actual resolver paths.
    """
    if rcode not in (0, 2, 3):
        raise ValueError("unsupported fixture RCODE")
    requests = []
    class Handler(socketserver.BaseRequestHandler):
        def handle(self):
            data, sock = self.request
            if len(requests) >= 64:
                return
            if len(data) < 12 or len(data) > 512:
                return
            cursor = 12
            while cursor < len(data) and data[cursor]:
                length = data[cursor]
                if length > 63 or cursor + length + 1 >= len(data):
                    return
                cursor += length + 1
            if cursor + 5 > len(data):
                return
            end = cursor + 5
            qtype, qclass = struct.unpack("!HH", data[cursor + 1:end])
            if struct.unpack("!H", data[4:6])[0] != 1 or qclass != 1:
                return
            answer = b""
            if rcode == 0 and address is not None and qtype == 1:
                packed = socket.inet_aton(address)
                answer = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 0, 4) + packed
            response = data[:2] + struct.pack("!HHHHH", 0x8180 | rcode, 1, bool(answer), 0, 0) + data[12:end] + answer
            requests.append({"query": base64.b64encode(data).decode(), "response": base64.b64encode(response).decode()})
            sock.sendto(response, self.client_address)
    with socketserver.UDPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True); thread.start()
        try:
            yield server.server_address, requests
        finally:
            server.shutdown(); thread.join(timeout=5)
            if thread.is_alive():
                raise RuntimeError("DNS fixture did not terminate")


def record_network(output, build, candidate, q, *, tls_fixture=None):
    """Capture Go twice and Rust once; never synthesize expected observations."""
    output.mkdir(parents=True, exist_ok=False)
    corpus = network_cases(q, tls_fixture=tls_fixture)
    def write(name, rows):
        (output / name).write_text("".join(json.dumps(row, ensure_ascii=True, sort_keys=True, separators=(",", ":")) + "\n" for row in rows), encoding="utf-8")
    write("inputs.jsonl", corpus)
    environment = dict(build.get("environment", os.environ))
    for key in ("HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy", "ALL_PROXY", "all_proxy", "REQUEST_METHOD", "TZ", "SSL_CERT_FILE", "SSL_CERT_DIR"):
        environment.pop(key, None)
    environment["TZ"] = "UTC"
    outputs = []
    for label, command in [("original-1", [build["binary"]]), ("original-2", [build["binary"]]), ("candidate", candidate)]:
        observed = []
        for case in corpus:
            observed.extend(q["invoke"](command, [case], base_environment=environment, evidence=output / (label + "-" + case["id"])))
            write(label + ".jsonl", observed)
        outputs.append(observed)
    unstable = [case["id"] for case, a, b in zip(corpus, outputs[0], outputs[1], strict=True) if a != b]
    differences = [case["id"] for case, a, b in zip(corpus, outputs[0], outputs[2], strict=True) if a != b]
    summary = {"cases": len(corpus), "differences": differences, "unstable_originals": unstable, "ordering_waivers": []}
    (output / "diff.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    provenance = {"go": build["receipt"], "generator_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  "qualify_sha256": hashlib.sha256(Path(q["__file__"]).read_bytes()).hexdigest(),
                  "inputs_sha256": hashlib.sha256((output / "inputs.jsonl").read_bytes()).hexdigest(),
                  "note": "Only actual subprocess stdout is an observation. Raw fixture replies remain input bytes."}
    (output / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")
    return summary
