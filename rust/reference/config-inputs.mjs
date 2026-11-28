const rows = [];
const add = (name, ...args) => rows.push({ fn: name, args });
const load = (text, kind = "file") => add("LoadCase", Buffer.from(text).toString("base64"), kind);
add("Defaults");
for (const kind of ["missing", "directory", "parent-file", "invalid"]) load("", kind);
for (const text of ["", " ", "\n", "{}", "null", "[]", "true", "false", '"config"', "1", "0", "-1", "1.2", "{} {}", "{} x", "null\nnull", "{", "{x}", '{"history":', '{"history":{', '{"history":null}', '{"history":{}}', '{"HISTORY":{"RETENTION_DAYS":3}}', '{"history":{"Max_Size_MB":4}}', '{"history":{"max_size_mb":null}}', '{"history":{"retention_days":1},"history":{"max_size_mb":2}}', '{"history":{"max_size_mb":2},"history":null}', '{"other":null}', '{"history":{"other":0}}', '{"history":true}', '{"history":[]}', '{"history":1}', '{"history":"x"}', '{"history":{"max_run_mb":1},"other":0}', '{"history":{"max_run_mb":-1},"other":0}', '{"history":{"max_run_mb":false},"other":0}', '{"history":{"max_run_mb":false,"retention_days":"x"}}', '{"history":{"max_run_mb":false', '{"history":{"max_run_mb":"\\ud800"}}', '{"history":{"max_run_mb":1e100}}', '{"history":{"max_run_mb":01}}', '{"history":{"max_run_mb":+1}}', '{"history":{"max_run_mb":NaN}}']) load(text);
for (const field of ["retention_days", "max_size_mb", "max_run_mb"]) {
  for (const value of ["0", "1", "30", "-1", "-9223372036854775808", "9223372036854775807", "9223372036854775808", "18446744073709551615", "18446744073709551616", "1.0", "1e0", "-0", "-0.0", "true", "null", '"1"', '""', "[]", "{}", "1e999"]) load(`{"history":{"${field}":${value}}}`);
  for (const first of ["1", "null", '"bad"', "-1"]) for (const second of ["2", "null", "-1"]) load(`{"history":{"${field}":${first},"${field}":${second}}}`);
}
for (const text of ['{"unknown":"\\ud800"}', '{"unknown":"\\uZZZZ"}', '{"unknown":"\\x"}', '{"unknown":"\n"}', '{"history":{"max_run_mb":1,}}', '{"history":{"max_run_mb":1} /* x */}', '{"history":{"max_run_mb":1}} trailing', '{}\u0000', '{"history":{"retention_dayſ":1}}', '{"history":{"max_ſize_mb":1}}']) load(text);
for (const bytes of [[0xff], [0x7b, 0x22, 0xff, 0x22, 0x3a, 0x30, 0x7d], [0x7b,0x22,0x68,0x69,0x73,0x74,0x6f,0x72,0x79,0x22,0x3a,0x7b,0x22,0x6d,0x61,0x78,0x5f,0x72,0x75,0x6e,0x5f,0x6d,0x62,0x22,0x3a,0x22,0xff,0x22,0x7d,0x7d]]) add("LoadCase", Buffer.from(bytes).toString("base64"), "file");
for (const ch of ['"', "'", "\\", "\0", "\t", "\n", "\u0007", "\u001b", "\u007f", "\u0085", "\u00a0", "\u1680", "\u2000", "\u200b", "\u2028", "\u202f", "\u2060", "\u3000", "\ufeff", "\ufffd", "😀"]) load(JSON.stringify({[ch]: 0}));
for (const text of ["truX", "tX", "trX", "fX", "faX", "falX", "falsX", "nX", "nuX", "nulX", "01", "1x", "truefalse", "nullx", "0.", "1.e2", "1e+", "1e-", "1eX", "[01]", "[1 2]", "{\"x\" 1}", "{\"x\":1 2}", "[true,]", '"\\u12X4"', '"\\uX234"', '"\\ud800\\ud800"', '"\\ud800\\udc00"', '"\\udc00"', '{"\\ud800":1}', '{"\\ud800\\udc00":1}', '{"\\udc00":1}', '{"history":{"max_run_mb":1E-2}}', '{"history":{"max_run_mb":1.e2}}', '{"history":{"max_run_mb":1eX}}', '{"history":{"max_run_mb":1e-}}', '{"history":{"max_run_mb":-x}}']) load(text);
add("LoadCase", "!", "file");
for (let control = 0; control < 32; control++) {
  load('{"unknown":"' + String.fromCharCode(control) + '"}');
  load('\n{\n"unknown":"' + String.fromCharCode(control) + '"}');
}
for (const code of [0xad, 0xe000, 0xffff, 0x10000, 0x1fae8, 0x1fae9, 0x2ebf0, 0xe0001, 0x100000, 0x10ffff]) load(JSON.stringify({[String.fromCodePoint(code)]: 0}));
for (const text of ['-01', '-00', '00', '[00]', '[-01]', '{"x":[01]}', '{"[":01}', '{"[":1e-}', '"\\uXXX4"', '"\\u123X"', '"\\u12X4\\u1234"', '"\\\\u12X4"']) load(text);
for (const depth of [1, 64, 127, 128, 129, 1000, 9998, 9999, 10000, 10001]) {
  const array = "[".repeat(depth) + "0" + "]".repeat(depth);
  load(array);
  load('{"unknown":' + array + '}');
  load('{"history":{"max_run_mb":' + array + '}}');
  load('{"unknown":' + "[".repeat(depth));
  load('{"unknown":' + '{"x":'.repeat(depth) + '0' + '}'.repeat(depth) + '}');
}
for (const prefix of ['{"x":"[\\\"', '{"x":truX,"y":', '{} ', '"[\\\"" ', '{"x":']) {
  load(prefix + '['.repeat(10001) + '0' + ']'.repeat(10001) + '}');
}
for (const xdg of ["", "/xdg", "/xdg/../config", "relative", "//server/share", "C:\\Users\\alex", "/"]) for (const home of ["", "/home/test", "/a/../b", "relative", "/"]) for (const present of [true, false]) add("DefaultPathCase", xdg, home, present);
await Bun.write(new URL("config-inputs.jsonl", import.meta.url), rows.map(row => JSON.stringify(row)).join("\n") + "\n");
