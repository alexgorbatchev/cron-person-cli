#[path = "recorded.rs"]
mod recorded;
use history_rs::history::Log;
use runner_rs::runner::{Context, ExecOptions, Runner};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use store_rs::store::Store;
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args[0] != "native" {
        println!(
            "{}",
            match recorded::scenario(args[0].clone()) {
                Ok(value) => serde_json::json!({"ok": value}),
                Err(error) => serde_json::json!({"error": error}),
            }
        );
        return;
    }
    let root = PathBuf::from(&args[1]);
    let store = Store::new(root.join("allowed.json")).unwrap();
    let log = Log::new(root.join("runs"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let ctx=Context::default();let out=Arc::new(Mutex::new(Vec::new()));let err=Arc::new(Mutex::new(Vec::new()));let mut id=String::new();
        let result = {
        let mut on_start=|run:&history_rs::history::GoString|id=run.text();
        let mut opts=ExecOptions::new(&root,&args[2]);opts.stdout=Some(out.clone());opts.stderr=Some(err.clone());opts.history=Some(&log);opts.grace=Duration::from_millis(args[3].parse().unwrap());opts.on_start=Some(&mut on_start);
        let runner=Runner::new(&store);let future=runner.exec(&ctx,opts);tokio::pin!(future);
        loop {tokio::select! {r=&mut future=>break r,()=tokio::time::sleep(Duration::from_millis(5))=>{if root.join("cancel").exists() {ctx.cancel();}}}}
        };
        println!("{}",serde_json::json!({"out":hex::encode(&*out.lock().unwrap()),"err":hex::encode(&*err.lock().unwrap()),"error":result.err().map(|e|e.to_string()).unwrap_or_default(),"id":id}));
    });
}
