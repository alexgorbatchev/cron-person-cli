//! Small real native server used by the unchanged whole-application HTTP replay.
use std::{env, io, path::PathBuf};
use store_rs::store::Store;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let port = args
        .windows(2)
        .find(|a| a[0] == "--port")
        .map(|a| a[1].as_str())
        .or_else(|| args.iter().find_map(|a| a.strip_prefix("--port=")))
        .unwrap_or("8080")
        .parse()?;
    let store = args
        .windows(2)
        .find(|a| a[0] == "--store")
        .map(|a| PathBuf::from(&a[1]))
        .map(Ok)
        .unwrap_or_else(store_rs::store::default_store_path)?;
    let server = dashboard_rs::dashboard::Server::bind(Store::new(store)?, port).await?;
    server.write_url(&mut io::stdout())?;
    server
        .serve(async {
            #[cfg(unix)]
            {
                if let Ok(mut terminate) =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                {
                    tokio::select! { _ = tokio::signal::ctrl_c() => (), _ = terminate.recv() => () }
                    return;
                }
            }
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
