"""Build and start the native application with Go and Bun absent from PATH."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import time

import rust_release

ROOT = Path(__file__).resolve().parents[1]
VERSION = '0.0.0-native-development-proof'


def native_environment(environment, isolated_tools):
    result = dict(environment)
    directories = result.get('PATH', '').split(os.pathsep)
    forbidden = {'go', 'go.exe', 'bun', 'bun.exe'}
    selected = []
    for index, directory in enumerate(directories):
        if not directory:
            continue
        source = Path(directory).absolute()
        if not any((source / name).is_file() for name in forbidden):
            selected.append(str(source))
            continue
        # Tool installations can share /usr/bin with the native linker. Keep
        # its actual tools available through owned links, without Go or Bun.
        destination = isolated_tools / str(index)
        destination.mkdir(parents=True, exist_ok=False)
        for tool in source.iterdir():
            if tool.name.lower() in forbidden:
                continue
            link = destination / tool.name
            try:
                link.symlink_to(tool, target_is_directory=tool.is_dir())
            except OSError:
                if not tool.is_file():
                    raise
                try:
                    os.link(tool.resolve(), link)
                except OSError:
                    shutil.copy2(tool, link)
        selected.append(str(destination))
    result['PATH'] = os.pathsep.join(selected)
    if not result['PATH']:
        raise ValueError('no native tool directories remain after removing Go and Bun')
    for name in ('go', 'bun'):
        if shutil.which(name, path=result['PATH']) is not None:
            raise ValueError(f'{name} remains executable through the proof PATH')
    result['GOROOT'] = ''
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path, required=True)
    args = parser.parse_args(argv)
    evidence = args.evidence.resolve()
    evidence.mkdir(parents=True, exist_ok=False)
    scratch_root = ROOT / '.tmp'
    scratch_root.mkdir(exist_ok=True)
    scratch = Path(tempfile.mkdtemp(prefix='native-build-proof-', dir=scratch_root))
    previous = dict(os.environ)
    started = time.monotonic()
    report = {'passed': False, 'version': VERSION, 'scratch': str(scratch)}
    try:
        environment = native_environment(previous, scratch / 'native-tools')
        environment['CRON_PERSON_GO_REFERENCE'] = str(scratch / 'absent-go-reference')
        os.environ.clear()
        os.environ.update(environment)
        target = rust_release.native_target()
        output = scratch / target.executable
        receipt = rust_release.build_native(VERSION, Path(environment.get(
            'CARGO_TARGET_DIR', ROOT / '.cache/rust-development')), output)
        report['build'] = receipt
        report['startup'] = rust_release.verify_binary(output, VERSION, target, run=True)
        report['passed'] = True
        report['go_and_bun_absent'] = True
    except (Exception, rust_release.CommandCancelled) as error:
        report['error'] = rust_release.failure_message(error)
        report['scratch_retained_for_inspection'] = str(scratch)
        return 128 + error.number if isinstance(error, rust_release.CommandCancelled) else 1
    finally:
        os.environ.clear()
        os.environ.update(previous)
        report['seconds'] = time.monotonic() - started
        (evidence / 'native-build-proof.json').write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps(report), flush=True)
        if report['passed']:
            shutil.rmtree(scratch)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
