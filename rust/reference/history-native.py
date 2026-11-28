"""Separate-process history parity. Fixtures are system-temp; build scratch is owned .tmp."""
import base64
import ctypes
import contextlib
import concurrent.futures
import json
import os
from pathlib import Path
import selectors
import signal
import resource
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
RUST = Path(os.environ.get('HISTORY_RUST_PROBE', ROOT/'rust/history-rs/target/debug/history-probe'))
ASSERTIONS = 0
CHILDREN = set()
PROCESSES = []

def check(condition, detail):
    global ASSERTIONS
    ASSERTIONS += 1
    if not condition:
        raise AssertionError(detail)

def query(binary, op, root, *args):
    result = subprocess.run([str(binary), op, str(root), *map(str, args)], capture_output=True, timeout=8, check=True)
    return json.loads(result.stdout)

def response(process):
    selector = selectors.DefaultSelector()
    try:
        selector.register(process.stdout, selectors.EVENT_READ)
        if not selector.select(8):
            raise TimeoutError('recorder response timeout')
        line = process.stdout.readline()
        if not line:
            raise AssertionError(f'recorder exited {process.poll()}')
        return json.loads(line)
    finally:
        selector.close()

def hold(binary, root, options=None, limited=False):
    command = [str(binary), 'hold', str(root)]
    if options is not None:
        command.append(json.dumps(options))
    def limit_output():
        signal.signal(signal.SIGXFSZ,signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE,(4096,4096))
    environment=os.environ.copy()
    if limited:
        # The intentional file-size fault also truncates LLVM's exit profile.
        # Core fault coverage comes from the /dev/full Rust test instead.
        environment['LLVM_PROFILE_FILE']=os.devnull
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,preexec_fn=limit_output if limited else None,env=environment,start_new_session=True)
    PROCESSES.append(process)
    answer = response(process)
    check('id' in answer, answer)
    return process, answer['id']

def send(process, op, data=None, **fields):
    request = dict(Op=op, **fields)
    if data is not None:
        request['Data'] = base64.b64encode(data).decode()
    process.stdin.write(json.dumps(request)+'\n')
    process.stdin.flush()
    if op == 'abandon':
        process.wait(timeout=8)
        return None
    return response(process)

def close(process):
    process.wait(timeout=8)
    check(process.returncode == 0, process.returncode)
    process.stdin.close()
    process.stdout.close()

def cleanup_processes():
    for process in PROCESSES:
        if process.poll() is None:
            os.killpg(process.pid,signal.SIGTERM)
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid,signal.SIGKILL)
                process.wait(timeout=8)
        for stream in [process.stdin,process.stdout,process.stderr]:
            if stream and not stream.closed:
                stream.close()
    for child in CHILDREN:
        os.kill(child,signal.SIGKILL);os.waitpid(child,0)
    CHILDREN.clear()
    PROCESSES.clear()

def run_checks(go):
    binaries = [go, RUST]
    with tempfile.TemporaryDirectory(prefix='rust-history-native-') as temporary, contextlib.ExitStack() as owned:
        owned.callback(cleanup_processes)
        root = Path(temporary)
        for raw in [b'bad\0root',os.fsencode(root)+b'/\xff-missing',b'']:
            answers=[query(reader,'root64',base64.b64encode(raw).decode()) for reader in binaries]
            check(answers[0]==answers[1],answers)
        for index, holder in enumerate(binaries):
            runs = root/f'holder-{index}'
            process, run_id = hold(holder, runs)
            records = [query(reader, 'get', runs, run_id) for reader in binaries]
            check(records[0] == records[1] and records[0]['status'] == 'running', records)
            path = runs/records[0]['task_id']/run_id
            check(path.stat().st_mode & 0o777 == 0o700, 'run mode')
            for filename in ['meta.json', 'run.lock', 'output.log']:
                check((path/filename).stat().st_mode & 0o777 == 0o600, filename)
            check(send(process, 'out', b'first') == 5, 'partial accepted')
            check(send(process, 'err', b'warning\n') == 8, 'stderr accepted')
            check(send(process, 'out', b' done\n\xff\x00\xe2\x82\n') == 11, 'raw accepted')
            check((path/'output.log').read_bytes() == b'[err] warning\n[out] first done\n[out] \xff\x00\xe2\x82\n', 'interleaving')
            for reader in binaries:
                check(query(reader, 'get', runs, run_id)['status'] == 'running', 'fresh open must not unlock holder')
                check(query(reader, 'tail', runs, run_id, 1)['output'] == base64.b64encode(b'[out] \xff\x00\xe2\x82\n').decode(), 'raw tail')
            check(send(process, 'warn', Message='native warning') is True, 'warn')
            followers = [subprocess.Popen([str(reader),'follow',str(runs),run_id,'0'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True) for reader in binaries]
            PROCESSES.extend(followers)
            check(send(process, 'out', b'final') == 5, 'final partial')
            check(send(process, 'finish', Code=7) is True, 'finish')
            close(process)
            final = [query(reader,'get',runs,run_id) for reader in binaries]
            check(final[0] == final[1] and final[0]['exit_code'] == 7 and final[0]['warnings'] == ['native warning'], final)
            for follower in followers:
                out, err = follower.communicate(timeout=8)
                check(follower.returncode == 0, err)
                answer = json.loads(out)
                check(answer['run'] == final[0] and base64.b64decode(answer['output']).endswith(b'[out] final\n'), answer)
            persisted = json.loads((path/'meta.json').read_bytes())
            check(persisted == final[0] and persisted['status'] == 'failed', 'persisted final')
            for tail in [0,1]:
                for mode in ['zero','short','error']:
                    answers=[query(reader,'writer',runs,run_id,tail,mode) for reader in binaries]
                    check(answers[0]==answers[1],answers)
            for reader in binaries:
                check(query(reader,'list',runs,json.dumps({'Dir':'/srv/a','Limit':1})) == [final[0]], 'filtered list')
                check(query(reader,'list',runs,json.dumps({'TaskID':'none'})) == [], 'unknown task')
                check(query(reader,'get',runs,'../'+run_id)['not_found'], 'unsafe id')
            (path/'run.lock').unlink()
            for reader in binaries:
                check(query(reader,'get',runs,run_id)['status'] == 'failed', 'finished no lock')

            for abrupt in ['abandon', 'kill']:
                process, dead_id = hold(holder, runs)
                if abrupt == 'kill':
                    child = send(process,'child')['child']
                    CHILDREN.add(child)
                    process.kill()
                    process.wait(timeout=8)
                    check(os.waitpid(child,os.WNOHANG) == (0,0), 'owned descendant must still be running during lock check')
                else:
                    send(process,'abandon')
                for reader in binaries:
                    interrupted = query(reader,'get',runs,dead_id)
                    check(interrupted['status'] == 'interrupted' and 'finished_at' not in interrupted and 'exit_code' not in interrupted, interrupted)
                dead_path = runs/interrupted['task_id']/dead_id
                check(json.loads((dead_path/'meta.json').read_bytes())['status'] == 'running', 'derived status must not persist')
                if abrupt == 'kill':
                    os.kill(child,signal.SIGKILL)
                    os.waitpid(child,0)
                    CHILDREN.remove(child)
                process.stdin.close(); process.stdout.close()

            process, live_id = hold(holder,runs)
            for reader in binaries:
                error = query(reader,'follow',runs,live_id,0,3)
                check(error['error'] == 'context deadline exceeded', error)
            check(send(process,'reject',Message='unauthorized') is True, 'reject')
            close(process)
            for reader in binaries:
                check(query(reader,'get',runs,live_id)['status'] == 'blocked', 'blocked')

            process,signal_id=hold(holder,runs)
            check(send(process,'signal') is True,'signal completion');close(process)
            for reader in binaries:
                final=query(reader,'get',runs,signal_id)
                check(final['status']=='failed' and final['error']=='signal: killed' and 'exit_code' not in final,final)

            # Keep a live run that is older than another run of the same task.
            process, live_id = hold(holder,runs)
            latest, latest_id = hold(holder,runs)
            check(send(latest,'finish') is True, 'latest completion');close(latest)
            for reader in binaries:
                check(query(reader,'prune',runs,1,1,'9999-01-01T00:00:00Z') is True, 'prune')
                ids = [r['id'] for r in query(reader,'list',runs)]
                check(set(ids) == {live_id,latest_id}, ids)
            check(send(process,'finish') is True,'live completion');close(process)

        # Identical fixed metadata fixtures prove scan, limit-before-read and pruning.
        for mode in ['age','size','disabled']:
            results=[]
            for index, binary in enumerate(binaries):
                fixture=root/f'{mode}-{index}';task=fixture/'task';task.mkdir(parents=True)
                (task/'task.json').write_text('{"dir":"/srv/a","command":"one"}')
                ids=['20200101T000000.000000Z-old','20200102T000000.000000Z-middle','20200103T000000.000000Z-latest']
                for run_id in ids:
                    directory=task/run_id;directory.mkdir();(directory/'meta.json').write_text(json.dumps(dict(id=run_id,task_id='task',dir='/srv/a',command='one',status='succeeded',started_at='2020-01-01T00:00:00Z')));(directory/'output.log').write_bytes(b'x'*100)
                (task/'20200103T000001.000000Z-young').mkdir();(task/'20200101T000001.000000Z-abandoned').mkdir();(task/'notes').mkdir()
                check(query(binary,'list',fixture,json.dumps({'Limit':1})) == [],'limit applies before absent metadata skip')
                age=1 if mode=='age' else 0;size=1 if mode=='size' else 0
                check(query(binary,'prune',fixture,age,size,'2020-01-03T00:00:02Z') is True,'fixture prune')
                results.append(sorted(p.name for p in task.iterdir()))
            check(results[0] == results[1],results)

        # Real permissions exercise I/O errors rather than turning errors into liveness.
        if os.geteuid() != 0:
            runs=root/'errors';process, run_id=hold(RUST,runs);run=query(go,'get',runs,run_id);path=runs/run['task_id']/run_id
            for denied, operations in [(runs,[('list',()),('get',(run_id,))]),(runs/run['task_id'],[('list',())]),(path/'run.lock',[('get',(run_id,)),('follow',(run_id,0,3))])]:
                original=denied.stat().st_mode & 0o777
                denied.chmod(0)
                try:
                    for op,args in operations:
                        errors=[query(binary,op,runs,*args) for binary in binaries]
                        check(errors[0] == errors[1] and 'permission denied' in errors[0]['error'],errors)
                finally:
                    denied.chmod(original)
            check(send(process,'finish') is True,'cleanup live');close(process)
            (path/'meta.json').write_text('{')
            errors=[query(binary,'get',runs,run_id) for binary in binaries]
            check(errors[0] == errors[1] and 'unexpected end of JSON input' in errors[0]['error'],errors)
            (path/'meta.json').write_text(json.dumps(run))
            (path/'output.log').unlink()
            errors=[query(binary,'tail',runs,run_id,0) for binary in binaries]
            check(errors[0] == errors[1] and 'opening run output' in errors[0]['error'],errors)
            (path/'output.log').mkdir()
            for op,args in [('tail',(run_id,0)),('tail',(run_id,1)),('follow',(run_id,0,3))]:
                errors=[query(binary,op,runs,*args) for binary in binaries]
                check(errors[0] == errors[1] and 'is a directory' in errors[0]['error'],errors)
            # Recursive setup reports the bad ancestor, not the requested leaf.
            broken=root/'not-directory';broken.write_bytes(b'x')
            errors=[query(binary,'hold',broken/'nested') for binary in binaries]
            check(errors[0] == errors[1] and 'not a directory' in errors[0]['error'],errors)

        fixture=root/'id-parsing';task=fixture/'task';task.mkdir(parents=True)
        ids=['20200101T000000,000000Z-comma','00000101T000000.000000Z-year-zero','20200101T000060.000000Z-leap','20200101T000000.00000Z-short','20200101T000000.0000000Z-long','20200101T000000.000000Z-','20200101T000000.000000Z-more-dashes']
        for run_id in ids:
            directory=task/run_id;directory.mkdir();(directory/'meta.json').write_text(json.dumps(dict(id=run_id,status='succeeded',started_at='2020-01-01T00:00:00Z')))
        listings=[query(binary,'list',fixture) for binary in binaries]
        check(listings[0] == listings[1],listings)
        for run_id in ids:
            results=[query(binary,'get',fixture,run_id) for binary in binaries]
            check(results[0] == results[1],results)

        capture_errors=[]
        for binary in binaries:
            fixture=root/'disk-limit'
            process,run_id=hold(binary,fixture,limited=True)
            check(send(process,'out',b'x'*65536)==65536,'full-disk capture must accept entire task write')
            check(send(process,'out',b'drain after error\n')==18,'capture error must keep draining')
            error=send(process,'finish');close(process)
            check('file too large' in error['error'],error)
            capture_errors.append(error['error'].replace(run_id,'RUN'))
            final=[query(reader,'get',fixture,run_id) for reader in binaries]
            check(final[0]==final[1] and final[0]['status']=='succeeded' and final[0]['exit_code']==0,final)
            shutil.rmtree(fixture)
        check(capture_errors[0]==capture_errors[1],capture_errors)

        if os.geteuid()!=0:
            fixture=root/'prune-failure';task=fixture/'task';task.mkdir(parents=True)
            old='20200101T000000.000000Z-old';latest='20200102T000000.000000Z-latest'
            (task/latest).mkdir()
            errors=[];remaining=[]
            for binary in binaries:
                directory=task/old;directory.mkdir();blocked=directory/'blocked';blocked.mkdir();(blocked/'retained').write_bytes(b'blocked');(directory/'other').write_bytes(b'removable')
                blocked.chmod(0)
                try:
                    error=query(binary,'prune',fixture,1,0,'2026-01-01T00:00:00Z')
                    check('permission denied' in error['error'],error)
                    errors.append(error);remaining.append(sorted(p.name for p in directory.iterdir()))
                finally:
                    blocked.chmod(0o700);shutil.rmtree(directory)
            check(errors[0]==errors[1],errors)
            check(remaining[0]==remaining[1],remaining)

        # Readers and pruners race actual publication/replacement from both writers.
        fixture=root/'concurrent'
        def publish(binary):
            for _ in range(5):
                process,run_id=hold(binary,fixture)
                send(process,'out',b'racing output\n')
                check(send(process,'finish') is True,'concurrent completion');close(process)
        def observe(binary):
            for _ in range(20):
                answer=query(binary,'list',fixture)
                check(isinstance(answer,list) and all(r['status'] in ['running','succeeded'] for r in answer),answer)
                now=time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime())
                check(query(binary,'prune',fixture,1,1,now) is True,'concurrent prune')
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as workers:
            futures=[workers.submit(operation,binary) for operation in [publish,observe] for binary in binaries]
            for future in futures:
                future.result(timeout=15)

def main():
    started=time.monotonic()
    # Adopt only descendants of this fixture so every deliberately orphaned task is reaped.
    libc=ctypes.CDLL(None,use_errno=True)
    if libc.prctl(36,1,0,0,0) != 0:
        raise OSError(ctypes.get_errno(),'PR_SET_CHILD_SUBREAPER')
    with tempfile.TemporaryDirectory(prefix='rust-history-native-build-',dir=ROOT/'.tmp') as build:
        go=Path(build)/'history-go'
        subprocess.run(['go','build','-o',str(go),'./rust/reference/history-native'],cwd=ROOT,env=dict(os.environ,GOTMPDIR=build),check=True)
        run_checks(go)
    print(json.dumps(dict(assertions=ASSERTIONS,seconds=round(time.monotonic()-started,3),result='pass',platform='linux',cleanup='owned processes reaped; fixtures and build scratch removed')))

if __name__ == '__main__':
    main()
