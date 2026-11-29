"""Deterministic domain inputs, recorded only by the production Go adapter."""
import base64
import json
from pathlib import Path

rows = []
schedules = ["* * * * *", "@hourly", "@daily", "@midnight", "@weekly", "@monthly", "@yearly", "@annually", "@reboot", "@every", "@unknown"]
fields = ["*", "?", "0", "1", "5", "7", "8", "31", "60", "-1", "+1", "01", "1-3", "3-1", "1,3", "1,3/2", "*/2", "*/5", "*/35", "*/60", "*/65535", "*/65536", "*/9223372036854775807", "*/9223372036854775808", "*/0", "*/-1", "1/2", "/2", "1//2", "1-2-3", ",", "1,", ",1", "1,,2", "JAN", "jan", "MON", "mon", "L", "W", "1#2", "2H", "0-7/2", "5-7", "5-7/2", "7-7/1"]
for i in range(5):
    for value in fields:
        parts = ["0", "9", "*", "*", "*"]
        parts[i] = value
        schedules.append(" ".join(parts))
schedules += ["0 9 * * MON-FRI", "0 9 1 * 1", "0 9 1 JAN MON", "0 9 */2 * MON", "0 */23 * * *", "0 0 * * 7-7", "0 0 * * 5,7"]
schedules += ["*/0 L * * *", "60 L * * *", "1-2-3 ? * * *", "*-invalid 9 * * *", "? 9 * * *", "1,,2 9 * * *", "0 9 * * 6-7/2", "0 9 * * 7/2", "1/9223372036854775808 9 * * *", "0 9 * * 6-7/9223372036854775807"]
for schedule in schedules:
    rows.append({"fn": "Describe", "args": [schedule]})
    rows.append({"fn": "ParseBytes", "args": [base64.b64encode((schedule+" echo 'two  spaces'\n").encode()).decode()]})
for content in [b"", b"\n", b"\r\n", b"# comment\r\nSHELL=/bin/bash\r\n@hourly  echo hi\r\n", b"KEY = '  spaced  '\nKEY=last\n", b"KEY=\xff\n@reboot echo \xfe\n", b"* * * * * echo hi\x00", b"* * * * * echo\rhi", b"@daily", b"no schedule", b"@reboot echo hi\r", b"#"+b"x"*65535, b"#"+b"x"*65534+b"\n", b"@daily echo\xc2\xa0hi\n"]:
    for fn in ["ParseBytes", "Hash"]:
        rows.append({"fn":fn, "args":[base64.b64encode(content).decode()]})
for kind in ["file", "directory", "missing", "symlink", "invalid"]:
    for content in [b"", b"# raw\r\nKEY='value'\r\n@daily echo hi\r\n", b"not a schedule\n", b"#" + b"x" * (1024 * 1024), b"\xff"]:
        rows.append({"fn":"FileCase", "args":[base64.b64encode(content).decode(), kind]})
for fn in ["ParseBytes", "Hash", "FileCase"]:
    for content in ["%", "Zg", "Zg==\r\n", "Zh=="]:
        rows.append({"fn":fn, "args":[content] + (["file"] if fn == "FileCase" else [])})
for prefix in ["TZ=", "CRON_TZ="]:
    for name in ["UTC", "Local", "", "..", "/UTC", "\\UTC", "Etc/../UTC"]:
        for tail in ["0 * * *", "bad * * 7", "0 * * 5-7/2"]:
            rows.append({"fn": "Describe", "args": [prefix + name + " " + tail]})
    for name in ["UTC", "Local", ""]:
        content = (prefix + name + " 0 * * * echo hi\n").encode()
        rows.append({"fn": "ParseBytes", "args": [base64.b64encode(content).decode()]})
for schedule in [" TZ=UTC\t0\n*\u00a0*\u2003* ", "TZ=UTC 0 * * * *", "TZ=../bad 0 * * * *", "TZ=UTC 0 * *", "tz=UTC 0 * * *"]:
    rows.append({"fn": "Describe", "args": [schedule]})
for prefix in ["TZ=", "CRON_TZ="]:
    for name in ["America/New_York", "Europe/London", "Asia/Tokyo", "Etc/GMT+3", "Invalid/CronPersonMissing", "UTC-ish"]:
        for tail in ["0 * * *", "bad * * 7", "0 * * 5-7/2"]:
            rows.append({"fn": "Describe", "args": [prefix + name + " " + tail]})
        content = (prefix + name + " 0 * * * echo hi\n").encode()
        rows.append({"fn": "ParseBytes", "args": [base64.b64encode(content).decode()]})
Path(__file__).with_suffix(".jsonl").write_text("".join(json.dumps(row)+"\n" for row in rows))
