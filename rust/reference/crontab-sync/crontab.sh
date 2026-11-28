#!/bin/sh
set -eu
: "${TEST_CRONTAB_FILE:?isolated fixture path required}"
printf '%s\n' "$*" >> "${TEST_CRONTAB_FILE}.calls"
case "$*" in
  -l)
    if [ -n "${TEST_CRONTAB_READ_ERROR:-}" ]; then
      printf '%s\n' "$TEST_CRONTAB_READ_ERROR" >&2
      exit 1
    fi
    if [ ! -f "$TEST_CRONTAB_FILE" ]; then
      printf '%s\n' 'no crontab for test-user' >&2
      exit 1
    fi
    /bin/cat "$TEST_CRONTAB_FILE"
    if [ -n "${TEST_CRONTAB_READ_BARRIER:-}" ]; then
      : > "${TEST_CRONTAB_READ_BARRIER}.reached"
      while [ ! -f "${TEST_CRONTAB_READ_BARRIER}.release" ]; do
        /bin/sleep 0.01
      done
    fi
    ;;
  -)
    if [ -n "${TEST_CRONTAB_WRITE_ERROR:-}" ]; then
      printf '%s\n' "$TEST_CRONTAB_WRITE_ERROR" >&2
      exit 1
    fi
    /bin/cat > "$TEST_CRONTAB_FILE"
    ;;
  *) exit 2 ;;
esac
