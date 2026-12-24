use jiff::Timestamp;
use std::path::PathBuf;
use tennoworth_collectors::diagnostics::{cli, router, Collector, Store};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let path = PathBuf::from(
        std::env::var("TENNOWORTH_DIAGNOSTICS_DB")
            .unwrap_or_else(|_| "/var/lib/tennoworth-diagnostics/diagnostics.db".into()),
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        return cli::run(
            &args,
            &Store::existing(&path)?,
            Timestamp::now(),
            &mut std::io::stdout(),
        );
    }
    let state = Collector::new(Store::open(&path)?);
    tennoworth_collectors::gate::serve(
        "diagnostics",
        state.clone(),
        Collector::tick,
        router(state),
        "TENNOWORTH_DIAGNOSTICS_PORT",
        8087,
    )
    .await
}
