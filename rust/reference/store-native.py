"""Native mixed-process persistence checks. No expected-result store implementation."""
import argparse
import hashlib
import json
import os
import pathlib
import selectors
import signal
import subprocess
import tempfile
import time

parser=argparse.ArgumentParser()
parser.add_argument("--go",required=True)
parser.add_argument("--rust",required=True)
parser.add_argument("--report")
args=parser.parse_args()
executables={"go":str(pathlib.Path(args.go).resolve()),"rust":str(pathlib.Path(args.rust).resolve())}
checks=[]
children=[]
traces={}
started=time.monotonic()

def check(condition,description):
    assert condition,description
    checks.append(description)

def line(child,timeout=5):
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout,selectors.EVENT_READ)
        assert selector.select(timeout),f"process output deadline: {child.args}"
    result=child.stdout.readline()
    assert result, f"process exited: {child.args}; {child.stderr.read().decode(errors='replace')}"
    return result.decode().rstrip("\n")

def trace_file(kind,fault=None,fault_path=None):
    return scratch/(kind+"-"+(fault or "order").replace(":","-")+("-directory" if fault_path else "")+".trace")

def launch(kind,path,mode="server",fault=None,trace=False,umask=-1,fault_path=None):
    command=[executables[kind],mode,str(path)]
    if fault or trace:
        prefix=["strace","-qq","-f","-yy","-o",str(trace_file(kind,fault,fault_path)),"-e","trace=fsync,rename,renameat,renameat2,write,close"]
        if fault_path is not None:prefix += ["-P",str(fault_path)]
        if fault:prefix += ["-e","inject="+fault]
        command=prefix+["--"]+command
    environment=os.environ.copy()
    environment.update(HOME=str(root),USERPROFILE=str(root),XDG_STATE_HOME=str(root),PATH="/usr/bin:/bin")
    child=subprocess.Popen(command,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,cwd=root,env=environment,start_new_session=True,bufsize=0,umask=umask)
    children.append(child)
    assert line(child)=="ready"
    return child

def send(child,text):
    child.stdin.write((text+"\n").encode());child.stdin.flush()

def call(child,text):
    send(child,text);return json.loads(line(child))

def stop(child,abrupt=False):
    if child.poll() is None:
        if abrupt: os.killpg(child.pid,signal.SIGKILL)
        else:
            child.stdin.close()
            try:child.wait(timeout=2)
            except subprocess.TimeoutExpired:os.killpg(child.pid,signal.SIGKILL)
    child.wait(timeout=5)
    for stream in [child.stdin,child.stdout,child.stderr]:
        if stream and not stream.closed:stream.close()

def records(names):
    return [dict(dir=str(root/name),path=str(root/name/".cronrc"),hash=hashlib.sha256(b"@daily true\r\n\xff").hexdigest(),allowed_at="2026-11-25T01:02:03.123456789Z") for name in names]

def seed(path,names):
    path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(json.dumps(records(names)))
    path.chmod(0o640)

def directory_fault_seen(kind,fault,directory):
    errno=fault.split("error=",1)[1].split(":",1)[0]
    return any("fsync(" in row and f"<{directory}>" in row and "= -1 "+errno in row and "(INJECTED)" in row
               for row in trace_file(kind,fault,directory).read_text().splitlines())

class Scratch(tempfile.TemporaryDirectory):
    def cleanup(self):
        for child in children:stop(child,abrupt=True)
        for trace in pathlib.Path(self.name).glob("*.trace"):
            traces[trace.name]=trace.read_text()
        if args.report:
            pathlib.Path(args.report+".traces.json").write_text(json.dumps(traces,indent=2)+"\n")
        super().cleanup()

try:
    with tempfile.TemporaryDirectory(prefix="rust-store-native-") as fixture, Scratch(prefix="rust-store-native-",dir=".tmp") as work:
        root=pathlib.Path(fixture);scratch=pathlib.Path(work).resolve()
        for name in ["a","b","c"]:
            (root/name).mkdir();(root/name/".cronrc").write_bytes(b"@daily true\r\n\xff")
        for reader_kind in executables:
            for writer_kind in executables:
                path=root/(reader_kind+writer_kind)/"allowed.json"
                seed(path,["a","b","c"])
                reader=launch(reader_kind,path)
                writer=launch(writer_kind,path)
                check(call(reader,"status "+str(root/"a"))["value"][0]=="allowed","raw snapshot hash "+reader_kind+writer_kind)
                snapshot=call(reader,"inspect "+str(root/"a"))["value"]
                check(bytes.fromhex(snapshot["hex"])==b"@daily true\r\n\xff" and snapshot["hash"]==hashlib.sha256(b"@daily true\r\n\xff").hexdigest(),"raw snapshot bytes and digest "+reader_kind+writer_kind)
                holder=launch(writer_kind,path,"hold")
                inode=(pathlib.Path(str(path)+".lock")).stat().st_ino
                send(writer,"deny "+str(root/"a"))
                with selectors.DefaultSelector() as selector:
                    selector.register(writer.stdout,selectors.EVENT_READ)
                    check(not selector.select(.06),"writer blocked under native lock "+reader_kind+writer_kind)
                replacement=path.with_suffix(".replacement");replacement.write_text(json.dumps(records(["a","b"])))
                replacement.replace(path)
                stop(holder)
                check(json.loads(line(writer))["error"] is None,"writer completes after release "+reader_kind+writer_kind)
                check([r["dir"] for r in json.loads(path.read_bytes())]==[str(root/"b")],"reload preserves external removal "+reader_kind+writer_kind)
                check(call(reader,"get "+str(root/"a"))["value"] is None,"cross-process revocation "+reader_kind+writer_kind)
                check(call(reader,"get "+str(root/"b"))["value"]["dir"]==str(root/"b"),"latest record retained "+reader_kind+writer_kind)
                check((pathlib.Path(str(path)+".lock")).stat().st_ino==inode,"stable lock inode "+reader_kind+writer_kind)
                check(path.stat().st_mode & 0o777==0o600,"committed mode "+reader_kind+writer_kind)
                check((pathlib.Path(str(path)+".lock")).stat().st_mode & 0o777==0o600,"lock mode "+reader_kind+writer_kind)
                path.write_bytes(b"{")
                check(call(reader,"list")["error"] is not None,"corrupt reload fails "+reader_kind+writer_kind)
                path.unlink()
                check(call(reader,"list")["value"]==[],"missing reload clears cache "+reader_kind+writer_kind)
                stop(reader);stop(writer)
        for kind in executables:
            new=root/(kind+"-new")/"deep"/"allowed.json"
            child=launch(kind,new,trace=True,umask=0o002)
            check(call(child,"deny "+str(root/"a"))["error"] is None,"first durable directory transaction "+kind)
            stop(child)
            trace=(scratch/(kind+"-order.trace")).read_text()
            syncs=[row for row in trace.splitlines() if "fsync(" in row]
            check(len(syncs)==4 and str(new.parent.parent) in syncs[0] and str(root) in syncs[1],"new directory entries synced into parents "+kind)
            check(".tmp>" in syncs[2] and str(new.parent) in syncs[3] and trace.index(syncs[2])<trace.index("rename")<trace.index(syncs[3]),"staging sync precedes rename then directory sync "+kind)
            check(all(p.stat().st_mode & 0o777==0o755 for p in [new.parent,new.parent.parent]),"directory mode under umask 002 "+kind)
            check(new.stat().st_mode & 0o777==0o600,"private state under umask 002 "+kind)
            failed=root/(kind+"-new-failed")/"deep"/"allowed.json"
            child=launch(kind,failed,fault="fsync:error=EIO:when=1")
            check(call(child,"deny "+str(root/"a"))["error"].startswith("creating state directory:"),"new ancestor sync error precedes lock and write "+kind)
            check(not failed.exists() and not pathlib.Path(str(failed)+".lock").exists(),"ancestor sync failure prevents state write "+kind)
            stop(child)
            path=root/kind/"allowed.json";seed(path,["a","b"])
            child=launch(kind,path)
            path.unlink();path.mkdir()
            check(call(child,"deny "+str(root/"a"))["error"].startswith("committing store file:"),"rename failure returned "+kind)
            check(call(child,"get "+str(root/"a"))["value"] is not None,"precommit failure retains memory "+kind)
            check(not list(path.parent.glob("allowed.json.[0-9]*.tmp")),"failed rename removes staging "+kind)
            stop(child);path.rmdir()
            for number in range(8):
                seed(path,["a","b"])
                child=launch(kind,path)
                send(child,"loop "+str(root/"a"));check(line(child)=="committed","writer has committed "+kind)
                time.sleep(.001+number*.001)
                stop(child,abrupt=True)
                check([r["dir"] for r in json.loads(path.read_bytes())]==[str(root/"b")],"killed writer retains complete committed records "+kind)
                recovery=launch("go" if kind=="rust" else "rust",path)
                check(call(recovery,"deny "+str(root/"a"))["error"] is None,"killed writer releases lock "+kind)
                check(not list(path.parent.glob("allowed.json.[0-9]*.tmp")),"cross-language staging cleanup "+kind)
                stop(recovery)
            # Injection counters belong to OS threads; a goroutine can migrate
            # after the staging fsync. Select the directory, not a call ordinal.
            for fault,phase,committed,fault_path in [("fsync:error=EIO:when=1","writing store temp file",False,None),("fsync:error=EIO:when=1","flushing store directory",True,path.parent),("rename,renameat,renameat2:error=EACCES:when=1","committing store file",False,None),("write:error=ENOSPC:when=2","writing store temp file",False,None)]:
                seed(path,["a","b"])
                child=launch(kind,path,fault=fault,fault_path=fault_path)
                result=call(child,"deny "+str(root/"a"))
                check(result["error"] is not None and result["error"].startswith(phase),"actual syscall fault "+kind+" "+fault+" "+str(result))
                visible=json.loads(path.read_bytes());saved=path.read_bytes()
                check(len(visible)==(1 if committed else 2),"visible commit boundary "+kind+" "+fault)
                path.unlink();path.mkdir()
                cached=call(child,"get "+str(root/"a"))["value"]
                check((cached is None)==committed,"memory follows visible commit "+kind+" "+fault)
                stop(child)
                if fault_path is not None:check(directory_fault_seen(kind,fault,fault_path),"directory fsync fault injected "+kind+" "+fault)
                path.rmdir();path.write_bytes(saved)
            # Unsupported directory-sync errors alone are suppressed.
            for errno in ["EINVAL","EOPNOTSUPP"]:
                fault=f"fsync:error={errno}:when=1"
                seed(path,["a","b"]);child=launch(kind,path,fault=fault,fault_path=path.parent)
                check(call(child,"deny "+str(root/"a"))["error"] is None,"directory sync unsupported allowlist "+kind+errno)
                stop(child)
                check(directory_fault_seen(kind,fault,path.parent),"unsupported directory fsync fault injected "+kind+errno)
        for trace in scratch.glob("*.trace"):
            traces[trace.name]=trace.read_text()
        for child in children:stop(child,abrupt=True)
        result={"assertions":len(checks),"seconds":time.monotonic()-started,"checks":checks,"traces":traces,"processes_reaped":len(children),"platform":os.uname().sysname,"limitations":["process death does not simulate power loss","no native macOS or Windows execution","no syscall close failure or EINTR injection","Allow/Schedulable excluded"]}
        if args.report:pathlib.Path(args.report).write_text(json.dumps(result,indent=2)+"\n")
        print(json.dumps({k:v for k,v in result.items() if k not in ["checks","traces"]}))
finally:
    for child in children:stop(child,abrupt=True)
