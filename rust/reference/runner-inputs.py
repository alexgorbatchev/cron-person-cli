"""Scenario inputs only; results always come from production Go Runner.Exec."""
import json
from pathlib import Path

def case(command=b'true', content=b'SHELL=/bin/sh\n@daily true\n', **kw):
    return {'fn':'Scenario','args':[json.dumps(dict(command=command.hex(),content=content.hex(),**({'stdin':''}|kw)),separators=(',',':'))]}

cases=[]
for history in ['', 'ok', 'broken']:
    for mode in ['allowed','unauthorized','changed','missing','orphan','corruptstore','loop']:
        cases.append(case(b'printf executed',history=history,mode=mode))
    for code in [0,1,2,7,42,127,255]:
        cases.append(case(f'printf output; exit {code}'.encode(),history=history))
    for content in [b'',b'# empty\n',b'bad cron\n',b'SHELL=/missing-shell\n@daily true\n',b'SHELL=\n@daily true\n',b'VALUE=raw\xff\nSHELL=/bin/sh\n@daily true\r\n']:
        cases.append(case(b'printf "%s" "$VALUE"',content,history=history))
    cases.append(case(cancel=True,history=history))
    cases.append(case(b'printf broken',history=history,broken=True))
    cases.append(case(b'cat; printf stderr >&2',history='' if history=='ok' else history,stdin=b'input\x00raw\xff\n'.hex()))
for n in [0,1,7,20,65536]:
    cases.append(case(b'printf "one\ntwo\nfragment"',history='ok',max=n))
for extra in [{},{'VALUE':'extra'},{'PWD':'wrong','CRON_PERSON_DIR':'wrong','CRON_PERSON_CRONRC':'wrong'},{'SHELL':'/missing-shell'}]:
    cases.append(case(b'printf "%s\n" "$VALUE" "$PWD" "$CRON_PERSON_DIR" "$CRON_PERSON_CRONRC"',b'SHELL=/bin/sh\nVALUE=file\n@daily true\n',extra=extra))
for shell in [b'/missing-shell',b'/bin/false',b'no-such-executable',b'.',b'/dev/null',b'/bin/sh\x00']:
    cases.append(case(content=b'SHELL='+shell+b'\n@daily true\n',history='ok'))
for size in [1,4096,65536,131072]:
    cases.append(case(f'head -c {size} /dev/zero'.encode(),history='ok',max=1024))
cases.append(case(history='finish-fail'))
cases.append(case(b'printf completed',history='prune-fail'))
cases.append(case(b'true\x00',history='ok'))
cases.append(case(b'printf completed',history='ok',extra={'VALUE':'nul\x00value'}))
cases.append(case(b'printf lookup',content=b'SHELL=sh\n@daily true\n',history='ok'))
cases.append(case(cancel=True,history='ok',extra={'VALUE':'nul\x00value'}))
cases.append(case(content=b'SHELL=no-such-executable\n@daily true\n',history='ok',extra={'VALUE':'nul\x00value'}))
Path('rust/reference/runner-inputs.jsonl').write_text(''.join(json.dumps(c,separators=(',',':'))+'\n' for c in cases))
print(len(cases))
