"""Real subprocess lifecycle checks; adoption/reaping is Linux-only evidence."""
import ctypes,hashlib,json,os,signal,subprocess,tempfile,time,shutil,sys
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
RUST=Path(os.environ.get('RUNNER_PROBE',ROOT/'.cache/rust-source-attribution-target/debug/runner-probe'))
ASSERTIONS=0
def check(value,detail):
    global ASSERTIONS
    ASSERTIONS+=1
    if not value:raise AssertionError(detail)

def wait_file(path,process):
    deadline=time.monotonic()+8
    while time.monotonic()<deadline:
        if path.exists() and path.read_bytes():return path.read_text().strip()
        if process.poll() is not None:raise AssertionError(process.communicate())
        time.sleep(.005)
    raise TimeoutError(path)

def terminate(process):
    if process.poll() is None:
        os.killpg(process.pid,signal.SIGTERM)
        try:process.wait(1)
        except subprocess.TimeoutExpired:os.killpg(process.pid,signal.SIGKILL);process.wait(3)
    for stream in [process.stdin,process.stdout,process.stderr]:
        if stream:stream.close()

def reap(pid):
    deadline=time.monotonic()+3
    while time.monotonic()<deadline:
        try:
            result=os.waitpid(pid,os.WNOHANG)
            if result[0]:return True
        except ChildProcessError:
            try:os.kill(pid,0)
            except ProcessLookupError:return True
        time.sleep(.005)
    return False

def suite(binaries):
    # Adopt grandchildren so the harness can verify termination AND reap them.
    libc=ctypes.CDLL(None,use_errno=True)
    check(libc.prctl(36,1,0,0,0)==0,'PR_SET_CHILD_SUBREAPER')
    for binary in binaries:
        for mode in ['term','kill','early-leader','drain','drain-failure','failure','raw','signal','cancel-success']:
            with tempfile.TemporaryDirectory(prefix='runner-native-') as temporary:
                root=Path(temporary);children=[];process=None
                try:
                    data=b'SHELL=/bin/sh\nVALUE=raw\xff\n@daily true\n';(root/'.cronrc').write_bytes(data)
                    (root/'allowed.json').write_text(json.dumps([dict(dir=str(root),path=str(root/'.cronrc'),hash=hashlib.sha256(data).hexdigest(),allowed_at='0001-01-01T00:00:00Z')]))
                    command={
                        'term':'sleep 30 & echo $! > child; echo ready > ready; wait',
                        'kill':"trap '' TERM; sleep 30 & echo $! > child; echo ready > ready; wait",
                        'early-leader':"trap 'exit 0' TERM; sh -c 'trap \"\" TERM; echo $$ > child; while :; do :; done' >/dev/null 2>&1 & echo ready > ready; wait",
                        'drain':'sleep 30 & echo $! > child; printf done',
                        'drain-failure':'sleep 30 & echo $! > child; printf done; exit 7',
                        'failure':'printf failed >&2; exit 7',
                        'raw':'printf "%s" "$VALUE"',
                        'signal':'kill -USR1 $$',
                        'cancel-success':"trap 'exit 0' TERM; echo ready > ready; while :; do :; done",
                    }[mode]
                    args=[str(binary),'native',str(root),command,'100'] if binary==RUST else [str(binary),str(root),command,'100ms']
                    process=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True,text=True)
                    started=time.monotonic()
                    if mode in ['term','kill','early-leader','drain','drain-failure']:
                        pid=int(wait_file(root/'child',process));children.append(pid)
                    if mode in ['term','kill','early-leader','cancel-success']:
                        wait_file(root/'ready',process);(root/'cancel').write_text('cancel')
                        cancel_at=time.monotonic()
                    stdout,stderr=process.communicate(timeout=5)
                    check(process.returncode==0,(stdout,stderr))
                    answer=json.loads(stdout)
                    metadata=next((root/'runs').glob('*/*/meta.json'));run=json.loads(metadata.read_text())
                    check(answer['id']==run['id'],answer)
                    check(run['status']!='running',run)
                    if mode in ['term','kill','early-leader']:
                        check('task failed' in answer['error'],answer)
                        if mode!='term':check(time.monotonic()-cancel_at>=.09,'killed before grace')
                        if mode=='early-leader':check('context canceled' in answer['error'],answer)
                        check(reap(pid),f'child {pid} survived cancellation');children.remove(pid)
                    elif mode in ['drain','drain-failure']:
                        check(time.monotonic()-started<3,'pipe drain unbounded')
                        check(run['status']==('succeeded' if mode=='drain' else 'failed'),run)
                        check(len(run.get('warnings') or [])==(1 if mode=='drain' else 0),run)
                        check(bytes.fromhex(answer['out'])==b'done',answer)
                    elif mode=='failure':check(run['exit_code']==7 and bytes.fromhex(answer['err'])==b'failed',answer)
                    elif mode=='signal':check('signal: user defined signal 1' in answer['error'] and run.get('exit_code') is None,answer)
                    elif mode=='cancel-success':check('context canceled' in answer['error'],answer)
                    else:check(bytes.fromhex(answer['out'])==b'raw\xff',answer)
                finally:
                    # This path also runs if an assertion or communicate times out.
                    if process:terminate(process)
                    for pid in children:
                        try:os.kill(pid,signal.SIGKILL)
                        except ProcessLookupError:pass
                        check(reap(pid),f'cleanup did not reap {pid}')
            check(not root.exists(),f'fixture leaked {root}')

def worker(binary,report,fail):
    """Run cleanup after an actual harness exception or external cancellation."""
    libc=ctypes.CDLL(None,use_errno=True)
    if libc.prctl(36,1,0,0,0)!=0:raise OSError(ctypes.get_errno())
    def interrupted(*_):raise KeyboardInterrupt()
    signal.signal(signal.SIGTERM,interrupted)
    process=None;children=[];answer={}
    try:
        with tempfile.TemporaryDirectory(prefix='runner-cancelled-') as temporary:
            root=Path(temporary)
            try:
                data=b'SHELL=/bin/sh\n@daily true\n';(root/'.cronrc').write_bytes(data)
                (root/'allowed.json').write_text(json.dumps([dict(dir=str(root),path=str(root/'.cronrc'),hash=hashlib.sha256(data).hexdigest(),allowed_at='0001-01-01T00:00:00Z')]))
                command="trap '' TERM; sleep 30 & echo $! > child; echo ready > ready; wait"
                args=[str(binary),str(root),command,'100ms'] if Path(binary)!=RUST else [str(binary),'native',str(root),command,'100']
                process=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True,text=True)
                child=int(wait_file(root/'child',process));wait_file(root/'ready',process)
                leader=os.getpgid(child);children=[child,leader]
                answer=dict(root=str(root),helper=process.pid,children=children,phase='ready')
                report.write_text(json.dumps(answer))
                if fail:raise RuntimeError('intentional harness failure')
                signal.pause()
            finally:
                if process:terminate(process)
                if children:
                    try:os.killpg(leader,signal.SIGTERM)
                    except ProcessLookupError:pass
                    time.sleep(.1)
                    try:os.killpg(leader,signal.SIGKILL)
                    except ProcessLookupError:pass
                    for pid in children:
                        if not reap(pid):raise AssertionError(f'worker cleanup failed to reap {pid}')
                answer['reaped']=True
    except KeyboardInterrupt:pass
    finally:
        answer['phase']='finished';answer['fixture_removed']=not root.exists()
        report.write_text(json.dumps(answer))

def cleanup_checks(binaries,scratch):
    for binary in binaries:
        for fail in [False,True]:
            report=scratch/f'{Path(binary).name}-{fail}.json'
            process=subprocess.Popen([sys.executable,__file__,'--worker',str(binary),str(report),str(int(fail))],stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True,text=True)
            try:
                if not fail:
                    wait_file(report,process)
                    os.kill(process.pid,signal.SIGTERM)
                stdout,stderr=process.communicate(timeout=8)
                check(process.returncode==(1 if fail else 0),(stdout,stderr))
                result=json.loads(report.read_text())
                check(result['phase']=='finished' and result['fixture_removed'] and result['reaped'],result)
                for pid in [result['helper'],*result['children']]:
                    try:os.kill(pid,0)
                    except ProcessLookupError:continue
                    raise AssertionError(f'worker left process {pid}')
                check(not Path(result['root']).exists(),result)
            finally:terminate(process)

def main():
    scratch=Path(tempfile.mkdtemp(prefix='runner-build-',dir=ROOT/'.tmp'))
    try:
        env=os.environ.copy();env['GOTMPDIR']=str(scratch)
        binaries=[RUST]
        if '--rust-only' not in sys.argv:
            go=scratch/'runner-go'
            subprocess.run(['go','build','-o',str(go),'./rust/reference/runner-native'],cwd=ROOT,env=env,check=True)
            binaries.insert(0,go)
        suite(binaries)
        cleanup_checks(binaries,scratch)
        print(json.dumps(dict(assertions=ASSERTIONS,platform='linux',fixtures='removed',children='terminated and reaped')))
    finally:shutil.rmtree(scratch)
if __name__=='__main__':
    if len(sys.argv)>1 and sys.argv[1]=='--worker':worker(sys.argv[2],Path(sys.argv[3]),bool(int(sys.argv[4])))
    else:main()
