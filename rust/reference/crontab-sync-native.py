"""Real, isolated Go/Rust processes; never resolves the user's crontab program."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
PARSER = argparse.ArgumentParser()
PARSER.add_argument('--go', type=Path)
PARSER.add_argument('--rust', type=Path, required=True)
ARGS = PARSER.parse_args()
PROGRAMS = {'rust': ARGS.rust.resolve()}
if ARGS.go:
    PROGRAMS['go'] = ARGS.go.resolve()
ASSERTIONS = 0
CHILDREN = []


def check(condition, message):
    global ASSERTIONS
    if not condition:
        raise AssertionError(message)
    ASSERTIONS += 1


def wait_for(path, process):
    deadline = time.monotonic() + 5
    while not path.exists():
        if process.poll() is not None:
            raise AssertionError(f'probe exited before {path}: {process.communicate()}')
        if time.monotonic() > deadline:
            raise AssertionError(f'timed out waiting for {path}')
        time.sleep(0.005)
    check(True, 'barrier reached')


class Fixture:
    def __init__(self, root):
        self.root = root
        self.bin = root / 'bin'
        self.bin.mkdir()
        executable = self.bin / 'crontab'
        shutil.copyfile(ROOT / 'rust/reference/crontab-sync/crontab.sh', executable)
        executable.chmod(0o700)
        self.state = root / 'state/allowed.json'
        self.table = root / 'table'
        self.table.write_bytes(b'@daily user\n')
        self.project = root / 'app'
        self.project.mkdir()
        (self.project / '.cronrc').write_bytes(b'@daily first-command\n')
        self.env = dict(os.environ, PATH=str(self.bin), TEST_CRONTAB_FILE=str(self.table),
                        TEST_CRONTAB_READ_ERROR='', TEST_CRONTAB_WRITE_ERROR='',
                        TEST_CRONTAB_READ_BARRIER='', PROBE_STARTED='')

    def start(self, language, operation, zero_umask=False, **environment):
        command = [str(PROGRAMS[language]), operation, str(self.state), '/opt/cron-person', '/config']
        if operation == 'allow':
            command.append(str(self.project))
        process = subprocess.Popen(command, env=dict(self.env, **environment), cwd=self.root,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True,
                                   preexec_fn=(lambda: os.umask(0)) if zero_umask else None)
        CHILDREN.append(process)
        return process

    def finish(self, process):
        stdout, stderr = process.communicate(timeout=5)
        check(process.returncode == 0, repr((process.returncode, stdout, stderr)))
        check(not stderr, repr(stderr))
        value = json.loads(stdout)
        check(not value['error'], bytes.fromhex(value['error']))
        return value

    def run(self, language, operation):
        return self.finish(self.start(language, operation))


def serialized(root, first, second, operation):
    fixture = Fixture(root)
    fixture.run(first, 'allow')
    barrier = root / 'barrier'
    leader = fixture.start(first, 'sync', TEST_CRONTAB_READ_BARRIER=str(barrier))
    wait_for(root / 'barrier.reached', leader)
    with (root / 'state/crontab.lock').open('rb') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            check(True, 'first updater holds OS lock')
        else:
            raise AssertionError('read barrier did not retain the state lock')
    if operation == 'sync':
        (fixture.project / '.cronrc').write_bytes(b'@daily second-command\n')
        fixture.run(second, 'allow')
    started = root / 'second.started'
    follower = fixture.start(second, operation, PROBE_STARTED=str(started))
    wait_for(started, follower)
    time.sleep(0.1)
    check(follower.poll() is None, 'second updater must wait for the held state lock')
    check(Path(str(fixture.table) + '.calls').read_bytes() == b'-l\n', 'second read must wait')
    (root / 'barrier.release').touch()
    fixture.finish(leader)
    fixture.finish(follower)
    check(Path(str(fixture.table) + '.calls').read_bytes() == b'-l\n-\n-l\n-\n', 'ordered read/write pairs')
    installed = fixture.table.read_bytes()
    check(installed.startswith(b'@daily user\n'), 'preserved user entry')
    if operation == 'sync':
        check(b'second-command' in installed and b'first-command' not in installed,
              'second sync reloads approved snapshots after acquiring the lock')
    else:
        check(b'cron-person managed block' not in installed, 'uninstall runs after sync')
    with (root / 'state/crontab.lock').open('rb') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        check(True, 'fresh-open OS lock released')


def limits_and_special_files(root, language):
    fixture = Fixture(root)
    fixture.run(language, 'allow')
    barrier = root / 'barrier'
    process = fixture.start(language, 'sync', TEST_CRONTAB_READ_BARRIER=str(barrier))
    wait_for(root / 'barrier.reached', process)
    fixture.table.write_bytes(b'external writer after read\n')
    (root / 'barrier.release').touch()
    fixture.finish(process)
    check(b'external writer' not in fixture.table.read_bytes(),
          'state lock does not serialize unrelated crontab writers')
    cronrc = fixture.project / '.cronrc'
    cronrc.unlink()
    os.mkfifo(cronrc, 0o600)
    result = fixture.run(language, 'preview')
    check(result['count'] == 0 and result['skipped'] == 1, 'FIFO rejected without blocking')
    check(b'# Directory:' not in bytes.fromhex(result['block']), 'nonregular file never scheduled')


def generated_command(root, language):
    fixture = Fixture(root)
    command = b"printf '%s' 'literal $HOME $(touch forbidden) `echo no` \\\\%'; & raw\xff"
    (fixture.project / '.cronrc').write_bytes(b'@daily ' + command + b'\n')
    fixture.run(language, 'allow')
    executable = root / "tool ' \\% $HOME"
    capture = root / 'arguments'
    executable.write_bytes(b'#!/bin/sh\nset -eu\nprintf \'%s\\0\' "$@" > "$CAPTURE_ARGUMENTS"\n')
    executable.chmod(0o700)
    # The probe uses fixed invocation paths; select a new one for this process.
    process = subprocess.run([str(PROGRAMS[language]), 'generate', str(fixture.state),
                              str(executable), '/config with % \\ and quote\''],
                             cwd=root, env=fixture.env, capture_output=True, timeout=5, check=True)
    block = bytes.fromhex(json.loads(process.stdout)['block'])
    line = next(line for line in block.splitlines() if line.startswith(b'@daily '))[7:]
    # This is the daemon's percent preprocessing; the shell itself must parse the rest.
    line = line.replace(b'\\%', b'%')
    result = subprocess.run(['/bin/sh', '-c', os.fsdecode(line)], cwd=root,
                            env=dict(fixture.env, CAPTURE_ARGUMENTS=str(capture)),
                            capture_output=True, timeout=5)
    check(result.returncode == 0 and not result.stderr, repr((result.returncode, result.stderr)))
    check(capture.read_bytes().split(b'\0') == [
        b'--store', os.fsencode(fixture.state), b'--config', b"/config with % \\ and quote'",
        b'exec', os.fsencode(fixture.project), b'--', command, b''], 'exact generated argv')
    check(not (root / 'forbidden').exists(), 'task text is not evaluated by the outer shell')


def directory_creation(root, language):
    fixture = Fixture(root)
    fixture.state = root / 'nested/parent/state/allowed.json'
    fixture.finish(fixture.start(language, 'uninstall', zero_umask=True))
    for directory in [root / 'nested', root / 'nested/parent', fixture.state.parent]:
        check(directory.stat().st_mode & 0o777 == 0o755, 'created directory mode with zero umask')
    check((fixture.state.parent / 'crontab.lock').stat().st_mode & 0o777 == 0o600,
          'stable state lock file mode')
    blocked = root / 'blocked'
    blocked.write_bytes(b'file')
    fixture.state = blocked / 'child/allowed.json'
    process = fixture.start(language, 'uninstall')
    stdout, stderr = process.communicate(timeout=5)
    check(process.returncode == 0 and not stderr, repr((stdout, stderr)))
    result = json.loads(stdout)
    check(result['errno'] == 20, 'typed ENOTDIR retained')
    check(bytes.fromhex(result['error']) == b'locking crontab updates: mkdir ' +
          os.fsencode(blocked) + b': not a directory', 'first failing ancestor diagnostic')


started = time.monotonic()
owned_root = Path(tempfile.mkdtemp(prefix='crontab-sync-native-', dir=ROOT / '.tmp'))
try:
    number = 0
    for first in PROGRAMS:
        for second in PROGRAMS:
            for operation in ('sync', 'uninstall'):
                root = owned_root / str(number)
                root.mkdir()
                serialized(root, first, second, operation)
                number += 1
    for language in PROGRAMS:
        for test in (limits_and_special_files, generated_command, directory_creation):
            root = owned_root / str(number)
            root.mkdir()
            test(root, language)
            number += 1
    check(all(child.poll() is not None for child in CHILDREN), 'all owned children reaped')
    print(json.dumps({'assertions': ASSERTIONS, 'children': len(CHILDREN),
                      'scenarios': number, 'seconds': time.monotonic() - started}))
finally:
    for child in CHILDREN:
        if child.poll() is None:
            os.killpg(child.pid, signal.SIGKILL)
            child.communicate(timeout=5)
    shutil.rmtree(owned_root)
