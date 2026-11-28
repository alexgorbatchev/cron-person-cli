"""Deterministic fixture inputs; expected observations come only from production Go."""
import json
from pathlib import Path

OUTPUT = Path(__file__).with_suffix('.jsonl')

def hx(value):
    return (value.encode() if isinstance(value, str) else value).hex()

def directory(name='app', content='@daily echo safe\n', **extra):
    return {'dir': hx(name), 'content': hx(content), **extra}

cases = []
def add(**case):
    cases.append({'fn': 'Scenario', 'args': [json.dumps(case, separators=(',', ':'))]})

add(operation='generate')
add(operation='generate', bin='')
for value in ['', ' ', '\t\n', '\u0085\u00a0\u2000', '.', '..', 'a/../b', '//a///b', '/', '\\', "a'b", '100%', '\\%']:
    for field in ['store', 'config', 'bin']:
        add(operation='generate', **{field: hx(value)})
for value in ['', ' ', '\t\u0085\u00a0', 'app', '/', '..', ' leading trailing ', "with'quote", '$() ` ; &', '100% \\% \\\\%']:
    add(operation='generate', directories=[{'dir':hx(value),'path':hx('raw.cronrc'),'tasks':[{'schedule':hx('@daily'),'command':hx('echo hello')}]}])
for bad in [b'\0', b'\r', b'\n', b'a\0b', b'\xff', '🦀'.encode()]:
    for field in ['store','config','bin']:
        add(operation='generate', **{field:hx(bad)})
    for field in ['dir','schedule','command']:
        entry={'dir':hx('app'),'path':hx(b'raw-\xff.cronrc'),'tasks':[{'schedule':hx('@daily'),'command':hx('echo ok')}]}
        if field=='dir': entry['dir']=hx(bad)
        else: entry['tasks'][0][field]=hx(bad)
        add(operation='generate',directories=[entry])
commands=['', 'printf hi', "printf '%s\\n' '$OUTER' `date`; $(touch nope)", '%', '\\%', '\\\\%', "'\\\\%''", 'a'*10000, b'raw\xff\xfe']
for command in commands:
    for schedule in ['@daily','0 */2 * * 5-7','raw schedule']:
        add(operation='generate',directories=[{'dir':hx("{ROOT}/project '100%\\\\"),'path':hx('{ROOT}/not-on-disk.cronrc'),'tasks':[{'schedule':hx(schedule),'command':hx(command)}]}])
add(operation='generate',directories=[{'dir':hx('zero-tasks'),'tasks':[]},{'dir':hx('app'),'tasks':[{'schedule':hx('@daily'),'command':hx('one')},{'schedule':hx('@hourly'),'command':hx('two')}]}])
for field in ['store','config']:
    add(operation='generate',cwd_gone=True,**{field:hx('relative')})
add(operation='generate',cwd_gone=True)
add(operation='generate',cwd_gone=True,store=hx(''),config=hx(''))
add(operation='unknown')

start='# >>> cron-person managed block (DO NOT EDIT DIRECTLY) >>>'
end='# <<< cron-person managed block <<<'
tables=['','@weekly user\n','@weekly user\n\n',f'{start}\nold\n{end}\n',f'head\r\n{start}\r\nold\r\n{end}\r\ntail',start+'\n',end+'\n',f'{start}\n{start}\n{end}',f'{start}\n{end}\n{start}\n{end}',b'raw\xff\n']
for operation in ['preview','sync','uninstall']:
    for table in tables:
        add(operation=operation,directories=[directory()],existing=hx(table))
    for mutation in ['changed','missing','orphan','directory','denied']:
        add(operation=operation,directories=[directory('a'),directory('b',mutation=mutation)],existing=hx('@weekly keep\n'))
    for content in ['', '# comment\n', 'ENV=secret\n', '@hourly printf \'%s\\n\' \'100%\'\n', '0 */2 * * 5-7 echo sunday\n']:
        add(operation=operation,directories=[directory(content=content)])
    for key,value in [('read_error','read denied'),('write_error','write denied'),('missing',True),('lock_fault','directory'),('lock_fault','parent_file'),('store_fault','missing'),('store_fault','directory')]:
        add(operation=operation,directories=[directory()],**{key:value})
    for field in ['bin','config']:
        for value in ['', ' ', 'bad\npath', b'raw\xff']:
            add(operation=operation,directories=[directory()],**{field:hx(value)})
    add(operation=operation,directories=[])
    add(operation=operation,directories=[directory('z'),directory('a'),directory('b',mutation='changed'),directory('c',mutation='missing'),directory('d',mutation='orphan'),directory('e',mutation='directory')])
    add(operation=operation,config=hx('bad\nconfig'),lock_fault='directory',read_error='read denied',directories=[directory('a',mutation='changed')])

OUTPUT.write_text(''.join(json.dumps(case,separators=(',',':'))+'\n' for case in cases))
print(json.dumps({'cases':len(cases),'path':str(OUTPUT)}))
