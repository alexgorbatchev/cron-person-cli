// Line-oriented migration probe transport.
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

fn serve(
    call: impl Fn(&Value) -> Result<String, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let reply = match call(&request) {
            Ok(value) => json!({"ok": value}),
            Err(error) => json!({"error": error}),
        };
        writeln!(io::stdout(), "{reply}")?;
    }
    Ok(())
}

fn argument(request: &Value, index: usize) -> String {
    request["args"][index]
        .as_str()
        .expect("string fixture argument")
        .to_owned()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        if request["fn"] == "NativeSystem" {
            return native_system(request);
        }
        let existing = hex::decode(argument(request, 1)).map_err(|_| "invalid existing hex")?;
        let managed = hex::decode(argument(request, 2)).map_err(|_| "invalid managed hex")?;
        match argument(request, 0).as_str() {
            "remove" => crontab_rs::native::remove_block(&existing),
            "merge" => crontab_rs::native::merge_crontab(&existing, &managed),
            _ => return Err("unknown text operation".into()),
        }
        .map(hex::encode)
        .map_err(|error| error.to_string())
    })
}

fn native_system(request: &Value) -> Result<String, String> {
    let operation = argument(request, 0);
    if !["read", "write"].contains(&operation.as_str()) {
        return Err("unknown process operation".into());
    }
    let directory = std::path::PathBuf::from(argument(request, 1));
    let content = hex::decode(argument(request, 2)).map_err(|_| "invalid content hex")?;
    let mut system =
        crontab_rs::native::SystemCrontab::inherited().map_err(|error| error.to_string())?;
    system.directory = directory.clone();
    system.environment.retain(|key, _| {
        !["PATH", "PATHEXT", "NoDefaultCurrentDirectoryInExePath"]
            .iter()
            .any(|name| key.to_string_lossy().eq_ignore_ascii_case(name))
    });
    for (name, value) in [
        ("PATH", directory.clone().into_os_string()),
        ("PATHEXT", ".com;.exe;.bat;.cmd".into()),
        ("NoDefaultCurrentDirectoryInExePath", "1".into()),
        ("NATIVE_CI_TOOL", "1".into()),
    ] {
        system.environment.insert(name.into(), value);
    }
    let result = if operation == "read" {
        system.read()
    } else {
        system.write(&content).map(|()| Vec::new())
    };
    let (data, error, errno, exit) = match result {
        Ok(bytes) => (bytes, Vec::new(), 0, None),
        Err(error) => (
            Vec::new(),
            replace_root(&error.bytes, directory.as_os_str().as_encoded_bytes()),
            error
                .source
                .as_ref()
                .and_then(std::io::Error::raw_os_error)
                .unwrap_or_default(),
            error
                .status
                .and_then(|status| status.code())
                .map(|code| code as u32),
        ),
    };
    Ok(json!({"data": hex::encode(data), "error": hex::encode(error), "errno": errno, "exit": exit}).to_string())
}

fn replace_root(bytes: &[u8], root: &[u8]) -> Vec<u8> {
    if root.is_empty() {
        return bytes.to_vec();
    }
    let mut output = Vec::new();
    let mut remaining = bytes;
    while let Some(index) = remaining
        .windows(root.len())
        .position(|value| value == root)
    {
        output.extend_from_slice(&remaining[..index]);
        output.extend_from_slice(b"<fixture>");
        remaining = &remaining[index + root.len()..];
    }
    output.extend_from_slice(remaining);
    output
}
