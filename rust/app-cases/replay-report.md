# App replay

Build: `bun rust/reference/cli-rust-run.mjs rust/app/target/debug/cron-person`

Passed: 554/556

Fallback rate: 96.6% (537/556 cases answered by the original)

## Failing cases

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
