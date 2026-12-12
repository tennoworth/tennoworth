//! Where the app's log lines go. They always go to stderr, which a release
//! build on Windows has nowhere to show. `TENNOWORTH_LOG` takes an env-filter
//! list that replaces [`DEFAULT_FILTER`]; `TENNOWORTH_LOG_FILE` adds a
//! JSON-lines copy at that path, appended to and readable only by the user,
//! for a dev session or a tool to read back. Nothing is written to disk unless
//! that variable names a file: these lines are free text, unlike the local
//! problem history. The library crates and panics still print to stderr only.

use std::fs::{File, OpenOptions};
use std::path::Path;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer};

const DEFAULT_FILTER: &str = "warn,tennoworth_desktop=info";

pub(crate) fn init() {
    let filter = match std::env::var("TENNOWORTH_LOG") {
        Ok(directives) => EnvFilter::try_new(&directives).unwrap_or_else(|e| {
            eprintln!("tennoworth: TENNOWORTH_LOG ignored ({e}); using {DEFAULT_FILTER}");
            EnvFilter::new(DEFAULT_FILTER)
        }),
        Err(_) => EnvFilter::new(DEFAULT_FILTER),
    };
    let file = std::env::var_os("TENNOWORTH_LOG_FILE").and_then(|path| {
        open_log(Path::new(&path))
            .map_err(|e| {
                eprintln!(
                    "tennoworth: TENNOWORTH_LOG_FILE not opened ({}): {e}",
                    Path::new(&path).display()
                )
            })
            .ok()
    });
    let stderr = fmt::layer().with_writer(std::io::stderr).with_ansi(false);
    let json = file.map(|file| {
        fmt::layer()
            .json()
            .with_writer(file)
            .with_ansi(false)
            .boxed()
    });
    if let Err(e) = tracing_subscriber::registry()
        .with(filter)
        .with(stderr)
        .with(json)
        .try_init()
    {
        eprintln!("tennoworth: logging not set up: {e}");
    }
}

fn open_log(path: &Path) -> std::io::Result<std::sync::Mutex<File>> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(std::sync::Mutex::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_file_is_appended_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs").join("desktop.jsonl");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "earlier\n").unwrap();
        {
            use std::io::Write;
            let file = open_log(&path).unwrap();
            writeln!(file.lock().unwrap(), "later").unwrap();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "earlier\nlater\n");

        let fresh = dir.path().join("new").join("desktop.jsonl");
        drop(open_log(&fresh).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn the_default_filter_parses() {
        assert!(EnvFilter::try_new(DEFAULT_FILTER).is_ok());
    }
}
