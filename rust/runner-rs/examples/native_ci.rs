//! Direct process consumer available without the generated bridge feature.
use history_rs::history::{GoString, Log};
use runner_rs::runner::{Context, ExecOptions, Runner};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use store_rs::store::Store;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let root = PathBuf::from(&args[0]);
    let store = Store::new(root.join("allowed.json"))?;
    let log = Log::new(root.join("runs"));
    let grace = Duration::from_millis(args[2].parse()?);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let context = Context::default();
        let output = Arc::new(Mutex::new(Vec::new()));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let mut id = String::new();
        let result = {
            let mut on_start = |run: &GoString| id = run.text();
            let mut input = tokio::io::empty();
            let mut options = ExecOptions::new(&root, &args[1]);
            options.stdout = Some(output.clone());
            options.stderr = Some(errors.clone());
            options.stdin = Some(&mut input);
            options.history = Some(&log);
            options.grace = grace;
            options.on_start = Some(&mut on_start);
            let runner = Runner::new(&store);
            let execution = runner.exec(&context, options);
            tokio::pin!(execution);
            loop {
                tokio::select! {
                    result = &mut execution => break result,
                    () = tokio::time::sleep(Duration::from_millis(5)) => {
                        if root.join("cancel").exists() { context.cancel(); }
                    }
                }
            }
        };
        println!(
            "{}",
            serde_json::json!({
                "out": hex(&output.lock().unwrap()), "err": hex(&errors.lock().unwrap()),
                "error": result.err().map(|error| error.to_string()).unwrap_or_default(), "id": id,
            })
        );
    });
    Ok(())
}
