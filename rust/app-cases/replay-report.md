# App replay

Build: `bun rust/reference/cli-rust-run.mjs rust/app/target/debug/cron-person`

Passed: 544/556

Fallback rate: 75.2% (418/556 cases answered by the original)

## Failing cases

### allow-cwd-corrupt-store-agent-0

Arguments: `allow .`

stderr:

```diff
- [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### allow-cwd-corrupt-store-agent-1

Arguments: `allow .`

stderr:

```diff
- ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### deny-cwd-corrupt-store-agent-0

Arguments: `deny .`

stderr:

```diff
- [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### deny-cwd-corrupt-store-agent-1

Arguments: `deny .`

stderr:

```diff
- ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### dir-status-cwd-corrupt-store-agent-0

Arguments: `dir status .`

stderr:

```diff
- [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### dir-status-cwd-corrupt-store-agent-1

Arguments: `dir status .`

stderr:

```diff
- ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### hook-export-bash-corrupt-store-agent-0

Arguments: `hook export bash`

stderr:

```diff
- [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### hook-export-bash-corrupt-store-agent-1

Arguments: `hook export bash`

stderr:

```diff
- ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### status-corrupt-store-agent-0

Arguments: `status`

stderr:

```diff
- [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### status-corrupt-store-agent-1

Arguments: `status`

stderr:

```diff
- ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### task-list-corrupt-store-agent-0

Arguments: `task list`

stderr:

```diff
- [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ [ERROR] loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```

### task-list-corrupt-store-agent-1

Arguments: `task list`

stderr:

```diff
- ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: invalid character 'o' in literal null (expecting 'u')
+ ERR: loading store from [CWD]/fixture/state/cron-person/allowed.json: expected ident at line 1 column 2
```
