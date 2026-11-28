"""Enforce crate-wide first-party coverage, including the actual native core."""
import json
from pathlib import Path
import sys

root=Path(__file__).resolve().parents[2]
source=root/'rust/history-rs/src'
report=json.loads(Path(sys.argv[1]).read_text())
generated={'lib.rs','wire.rs'}
expected={p.resolve() for p in source.glob('*.rs') if p.name not in generated|{'entry.rs'}}
files={Path(f['filename']).resolve():f['summary'] for data in report['data'] for f in data['files']}
missing=expected-files.keys()
if missing:
    raise SystemExit(f'Coverage missing first-party files: {sorted(map(str,missing))}')

def totals(paths):
    result={}
    for metric in ['lines','functions']:
        count=sum(files[p][metric]['count'] for p in paths)
        covered=sum(files[p][metric]['covered'] for p in paths)
        result[metric]=dict(count=count,covered=covered,percent=100*covered/count)
    return result

result=dict(first_party=totals(expected),native_core=totals(expected-{source.resolve()/'port.rs'}),files={p.name:files[p] for p in sorted(expected)},excluded={'generated':['src/lib.rs','src/wire.rs'],'entry':'declarations only; no executable statements','tests':'all tests/support modules and integration tests','dependencies':'all dependency crates'},platform='linux',threshold=90)
Path(sys.argv[2]).write_text(json.dumps(result,indent=2)+'\n')
print(json.dumps({k:result[k] for k in ['first_party','native_core','threshold','platform']}))
if any(value['percent']<90 for group in [result['first_party'],result['native_core']] for value in group.values()):
    raise SystemExit('First-party or native core coverage below 90%')
