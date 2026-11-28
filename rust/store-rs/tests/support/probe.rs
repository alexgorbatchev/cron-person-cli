use std::{
    env,
    io::{self, BufRead, Write},
    process,
};
use store_rs::store::Store;
#[cfg(feature = "bridge")]
mod fixture;
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        process::exit(1)
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    #[cfg(feature = "bridge")]
    if args.get(1).is_some_and(|s| s == "scenario") {
        use std::io::Read;
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        print!("{}", fixture::run(&input)?);
        return Ok(());
    }
    if args.get(1).is_some_and(|s| s == "hold") {
        let mut path = std::path::PathBuf::from(args.get(2).ok_or("missing path")?);
        let mut name = path.into_os_string();
        name.push(".lock");
        path = name.into();
        let mut guard = filelock_rs::filelock::lock_path(&path)?;
        println!("ready");
        io::stdout().flush()?;
        let _ = io::stdin().lock().lines().next();
        guard.release()?;
        return Ok(());
    }
    let st = Store::new(args.get(2).ok_or("missing path")?)?;
    println!("ready");
    io::stdout().flush()?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let (op, arg) = line.split_once(' ').unwrap_or((&line, ""));
        if op == "loop" {
            st.deny(arg)?;
            println!("committed");
            io::stdout().flush()?;
            loop {
                st.deny(arg)?;
            }
        }
        let result = match op {
            "deny" => st.deny(arg).map(|_| serde_json::Value::Null),
            "list" => st.list().and_then(|r| {
                serde_json::to_value(r).map_err(|e| store_rs::store::Error::Message(e.to_string()))
            }),
            "get" => st.get(arg).and_then(|r| {
                serde_json::to_value(r).map_err(|e| store_rs::store::Error::Message(e.to_string()))
            }),
            "status" => st.status(arg).and_then(|r| {
                serde_json::to_value(r).map_err(|e| store_rs::store::Error::Message(e.to_string()))
            }),
            "inspect" => st.inspect(arg).map(|in_| {
                let bytes=in_.snapshot.unwrap_or_default();
                let hex:String=bytes.iter().map(|b| format!("{b:02x}")).collect();
                serde_json::json!({"status":in_.status,"record":in_.record,"hex":hex,"hash":store_rs::store::compute_hash(&bytes)})
            }),
            "quit" => return Ok(()),
            _ => Err(store_rs::store::Error::Message("unknown command".into())),
        };
        let output = match result {
            Ok(v) => serde_json::json!({"value":v,"error":null}),
            Err(e) => serde_json::json!({"value":null,"error":e.to_string()}),
        };
        println!("{output}");
        io::stdout().flush()?;
    }
    Ok(())
}
