use std::sync::Arc;

use outtakes_daemon::Daemon;

fn main() {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    builder.enable_all();
    let runtime = builder.build().expect("tokio runtime");
    let result: Result<(), String> = runtime.block_on(async {
        let logf = Arc::new(|msg: String| {
            eprintln!("outtakesd: {msg}");
        });
        let daemon = Daemon::new(logf).await?;
        daemon.run().await
    });
    if let Err(err) = result {
        eprintln!("outtakesd: {err}");
        std::process::exit(1);
    }
}
