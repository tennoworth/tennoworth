use jiff::Timestamp;
use std::io::IsTerminal as _;
use std::path::PathBuf;
use tennoworth_collectors::feedback::{cli, router, Collector, Store};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let path = PathBuf::from(
        std::env::var("TENNOWORTH_FEEDBACK_DB")
            .unwrap_or_else(|_| "/var/lib/tennoworth-feedback/feedback.db".into()),
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let mut out = std::io::stdout();
        anyhow::ensure!(
            args.first().is_none_or(|command| command != "picture") || !out.is_terminal(),
            "send the picture to a file: picture <number> > report.png"
        );
        return cli::run(
            &args,
            &mut Store::existing(&path)?,
            Timestamp::now(),
            &mut std::io::stdin(),
            &mut out,
        );
    }
    let state = Collector::new(Store::open(&path)?);
    tennoworth_collectors::gate::serve(
        "feedback",
        state.clone(),
        Collector::tick,
        router(state),
        "TENNOWORTH_FEEDBACK_PORT",
        8086,
    )
    .await
}
