//! The dev harness: a control socket for a running dev build, so a script
//! (`scripts/devctl.ts`) can run JavaScript in any window, call commands the
//! way the webview does, emit events, list windows and read the database.
//!
//! Compiled only with the `dev-harness` feature, which `scripts/dev-desktop.ts`
//! turns on and a release build refuses (main.rs). It listens on 127.0.0.1 at
//! a random port and answers only requests carrying the token it writes,
//! readable by the user only, to `devctl.json` in the app's config directory.
//!
//! The protocol is one JSON object per line each way:
//! `{"token": "...", "op": "eval", ...}` answered by `{"ok": true, "value": ...}`
//! or `{"ok": false, "error": "..."}`.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Listener, Manager};

const REPLY_EVENT: &str = "devctl:reply";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_ROWS: usize = 500;

/// What the socket asks of the running app; the Tauri side implements it, and
/// the tests stand in for it.
trait Ops: Send + Sync {
    fn eval(&self, window: &str, body: &str, timeout: Duration) -> Result<Value, String>;
    fn emit(&self, event: &str, payload: Value) -> Result<(), String>;
    fn windows(&self) -> Value;
    fn devtools(&self, window: &str) -> Result<(), String>;
    fn db_path(&self) -> Result<PathBuf, String>;
    fn about(&self) -> Value;
}

/// The script that runs `body` as an async function in a window and sends its
/// result back as a [`REPLY_EVENT`]. A value JSON cannot carry comes back as
/// its string form rather than failing the call.
fn wrap(id: u64, body: &str) -> String {
    format!(
        r#"(async () => {{
  const send = (reply) => window.__TAURI__.event.emit({event:?}, Object.assign({{ id: {id} }}, reply));
  try {{
    const value = await (async () => {{
{body}
    }})();
    let plain;
    try {{ plain = JSON.parse(JSON.stringify(value === undefined ? null : value)); }} catch (_) {{ plain = String(value); }}
    await send({{ ok: true, value: plain }});
  }} catch (e) {{
    await send({{ ok: false, error: String((e && e.message) || e) }});
  }}
}})();"#,
        event = REPLY_EVENT,
    )
}

fn timeout_of(request: &Value) -> Duration {
    request
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_TIMEOUT)
        .min(MAX_TIMEOUT)
}

fn text<'a>(request: &'a Value, key: &str) -> Result<&'a str, String> {
    request
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string field `{key}`"))
}

fn dispatch(request: &Value, ops: &dyn Ops) -> Result<Value, String> {
    let window = request
        .get("window")
        .and_then(Value::as_str)
        .unwrap_or("main");
    match text(request, "op")? {
        "ping" => Ok(ops.about()),
        "windows" => Ok(ops.windows()),
        "eval" => ops.eval(window, text(request, "js")?, timeout_of(request)),
        // Through the webview's own IPC, so the capability and argument
        // checks a real caller meets apply here too.
        "invoke" => {
            let cmd = text(request, "cmd")?;
            let args = request.get("args").cloned().unwrap_or_else(|| json!({}));
            let body = format!(
                "return await window.__TAURI__.core.invoke({}, {});",
                Value::from(cmd),
                args
            );
            ops.eval(window, &body, timeout_of(request))
        }
        "emit" => {
            let payload = request.get("payload").cloned().unwrap_or(Value::Null);
            ops.emit(text(request, "event")?, payload)
                .map(|()| Value::Null)
        }
        "devtools" => ops.devtools(window).map(|()| Value::Null),
        "sql" => query(&ops.db_path()?, text(request, "query")?),
        other => Err(format!("unknown op `{other}`")),
    }
}

/// One request line to one reply line. The token is compared before anything
/// in the request is looked at.
fn handle_line(line: &str, token: &str, ops: &dyn Ops) -> String {
    let reply = match serde_json::from_str::<Value>(line) {
        Err(e) => Err(format!("not JSON: {e}")),
        Ok(request) if request.get("token").and_then(Value::as_str) != Some(token) => {
            Err("bad token".to_string())
        }
        Ok(request) => dispatch(&request, ops),
    };
    match reply {
        Ok(value) => json!({ "ok": true, "value": value }),
        Err(error) => json!({ "ok": false, "error": error }),
    }
    .to_string()
}

/// Runs one statement on a read-only connection, so the harness can look at
/// the database but never change it under the app.
fn query(db: &Path, sql: &str) -> Result<Value, String> {
    use rusqlite::{types::ValueRef, Connection, OpenFlags};
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("opening {}: {e}", db.display()))?;
    conn.pragma_update(None, "query_only", true)
        .map_err(|e| e.to_string())?;
    let mut statement = conn.prepare(sql).map_err(|e| e.to_string())?;
    let columns: Vec<String> = statement.column_names().map(str::to_string).collect();
    let width = columns.len();
    let mut rows = statement.query([]).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut truncated = false;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        if out.len() == MAX_ROWS {
            truncated = true;
            break;
        }
        let mut cells = Vec::with_capacity(width);
        for i in 0..width {
            cells.push(match row.get_ref(i).map_err(|e| e.to_string())? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(x) => json!(x),
                ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                ValueRef::Blob(b) => json!(format!("<{} bytes>", b.len())),
            });
        }
        out.push(Value::Array(cells));
    }
    Ok(json!({ "columns": columns, "rows": out, "truncated": truncated }))
}

struct TauriOps {
    app: AppHandle,
    next: AtomicU64,
    waiting: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>,
}

impl Ops for TauriOps {
    fn eval(&self, window: &str, body: &str, timeout: Duration) -> Result<Value, String> {
        let target = self
            .app
            .get_webview_window(window)
            .ok_or_else(|| format!("no window `{window}`"))?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        crate::poison::guard(&self.waiting).insert(id, tx);
        let sent = target.eval(wrap(id, body)).map_err(|e| e.to_string());
        let reply = sent.and_then(|()| {
            rx.recv_timeout(timeout)
                .map_err(|_| format!("no reply from `{window}` within {timeout:?}"))
        });
        crate::poison::guard(&self.waiting).remove(&id);
        let reply = reply?;
        if reply.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(reply.get("value").cloned().unwrap_or(Value::Null))
        } else {
            Err(reply
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the script failed")
                .to_string())
        }
    }

    fn emit(&self, event: &str, payload: Value) -> Result<(), String> {
        self.app.emit(event, payload).map_err(|e| e.to_string())
    }

    fn windows(&self) -> Value {
        let mut windows: Vec<Value> = self
            .app
            .webview_windows()
            .into_iter()
            .map(|(label, w)| {
                json!({
                    "label": label,
                    "title": w.title().ok(),
                    "visible": w.is_visible().ok(),
                    "url": w.url().ok().map(|u| u.to_string()),
                    "size": w.inner_size().ok().map(|s| [s.width, s.height]),
                })
            })
            .collect();
        windows.sort_by(|a, b| a["label"].as_str().cmp(&b["label"].as_str()));
        Value::Array(windows)
    }

    fn devtools(&self, window: &str) -> Result<(), String> {
        let target = self
            .app
            .get_webview_window(window)
            .ok_or_else(|| format!("no window `{window}`"))?;
        target.open_devtools();
        Ok(())
    }

    fn db_path(&self) -> Result<PathBuf, String> {
        self.app
            .path()
            .app_data_dir()
            .map(|dir| dir.join("tennoworth.db"))
            .map_err(|e| e.to_string())
    }

    fn about(&self) -> Value {
        json!({
            "pid": std::process::id(),
            "version": env!("CARGO_PKG_VERSION"),
            "identifier": self.app.config().identifier,
        })
    }
}

/// Opens the socket and writes the handshake file. A failure is logged and
/// leaves the app running without the harness.
pub(crate) fn start(app: &AppHandle) {
    if let Err(e) = try_start(app) {
        tracing::error!("dev harness not started: {e}");
    }
}

fn try_start(app: &AppHandle) -> Result<(), String> {
    // The overlay and notice windows have no event permissions of their own;
    // the harness needs them to send results back from any window.
    app.add_capability(
        tauri::ipc::CapabilityBuilder::new("dev-harness")
            .windows(["main", "relic-overlay", "game-notice"])
            .permission("core:event:allow-emit"),
    )
    .map_err(|e| format!("capability: {e}"))?;

    let waiting: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>> = Arc::default();
    let replies = waiting.clone();
    app.listen_any(REPLY_EVENT, move |event| {
        let Ok(reply) = serde_json::from_str::<Value>(event.payload()) else {
            return;
        };
        let Some(id) = reply.get("id").and_then(Value::as_u64) else {
            return;
        };
        if let Some(tx) = crate::poison::guard(&replies).remove(&id) {
            let _ = tx.send(reply);
        }
    });

    let mut bytes = [0u8; 32];
    {
        use rand::{rngs::SysRng, TryRng};
        SysRng
            .try_fill_bytes(&mut bytes)
            .map_err(|e| format!("token: {e}"))?;
    }
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();

    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let handshake = dir.join("devctl.json");
    let body = json!({ "port": port, "token": token, "pid": std::process::id() });
    atomic_file::write(
        &handshake,
        body.to_string().as_bytes(),
        atomic_file::Access::Private,
    )
    .map_err(|e| format!("{}: {e}", handshake.display()))?;

    let ops: Arc<dyn Ops> = Arc::new(TauriOps {
        app: app.clone(),
        next: AtomicU64::new(1),
        waiting,
    });
    std::thread::Builder::new()
        .name("dev-harness".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let (ops, token) = (ops.clone(), token.clone());
                let _ = std::thread::Builder::new()
                    .name("dev-harness-conn".into())
                    .spawn(move || serve(stream, &token, ops.as_ref()));
            }
        })
        .map_err(|e| format!("thread: {e}"))?;
    tracing::info!(
        "dev harness on 127.0.0.1:{port}, handshake {}",
        handshake.display()
    );
    Ok(())
}

fn serve(stream: TcpStream, token: &str, ops: &dyn Ops) {
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let reply = handle_line(&line, token, ops);
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        db: PathBuf,
        evals: Mutex<Vec<(String, String)>>,
    }

    impl Ops for Fake {
        fn eval(&self, window: &str, body: &str, _: Duration) -> Result<Value, String> {
            self.evals
                .lock()
                .unwrap()
                .push((window.to_string(), body.to_string()));
            Ok(json!("ran"))
        }
        fn emit(&self, _: &str, _: Value) -> Result<(), String> {
            Ok(())
        }
        fn windows(&self) -> Value {
            json!([])
        }
        fn devtools(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn db_path(&self) -> Result<PathBuf, String> {
            Ok(self.db.clone())
        }
        fn about(&self) -> Value {
            json!({ "pid": 1 })
        }
    }

    fn fake() -> (tempfile::TempDir, Fake) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE setting (key TEXT, value TEXT, data BLOB);
             INSERT INTO setting VALUES ('a', '1', x'0102'), ('b', NULL, NULL);",
        )
        .unwrap();
        (
            dir,
            Fake {
                db,
                evals: Mutex::default(),
            },
        )
    }

    fn call(fake: &Fake, request: Value) -> Value {
        serde_json::from_str(&handle_line(&request.to_string(), "t0k", fake)).unwrap()
    }

    #[test]
    fn a_request_without_the_token_is_refused_before_it_is_read() {
        let (_dir, fake) = fake();
        let reply = call(&fake, json!({ "token": "nope", "op": "eval", "js": "1" }));
        assert_eq!(reply, json!({ "ok": false, "error": "bad token" }));
        let reply = call(&fake, json!({ "op": "ping" }));
        assert_eq!(reply["ok"], false);
        assert!(fake.evals.lock().unwrap().is_empty());
        let garbled: Value = serde_json::from_str(&handle_line("{not json", "t0k", &fake)).unwrap();
        assert_eq!(garbled["ok"], false);
    }

    #[test]
    fn invoke_goes_through_the_webview_ipc_of_the_named_window() {
        let (_dir, fake) = fake();
        let reply = call(
            &fake,
            json!({ "token": "t0k", "op": "invoke", "cmd": "eelog_status", "args": { "x": "y\"z" } }),
        );
        assert_eq!(reply, json!({ "ok": true, "value": "ran" }));
        let reply = call(
            &fake,
            json!({ "token": "t0k", "op": "eval", "window": "relic-overlay", "js": "return 2" }),
        );
        assert_eq!(reply["ok"], true);
        let evals = fake.evals.lock().unwrap();
        assert_eq!(evals[0].0, "main");
        assert_eq!(
            evals[0].1,
            r#"return await window.__TAURI__.core.invoke("eelog_status", {"x":"y\"z"});"#
        );
        assert_eq!(evals[1], ("relic-overlay".into(), "return 2".into()));
    }

    #[test]
    fn sql_reads_rows_and_cannot_write() {
        let (_dir, fake) = fake();
        let reply = call(
            &fake,
            json!({ "token": "t0k", "op": "sql", "query": "SELECT key, value, data FROM setting ORDER BY key" }),
        );
        assert_eq!(
            reply["value"],
            json!({
                "columns": ["key", "value", "data"],
                "rows": [["a", "1", "<2 bytes>"], ["b", null, null]],
                "truncated": false,
            })
        );
        for write in [
            "DELETE FROM setting",
            "UPDATE setting SET value = 'x'",
            "CREATE TABLE t (x)",
        ] {
            let reply = call(
                &fake,
                json!({ "token": "t0k", "op": "sql", "query": write }),
            );
            assert_eq!(reply["ok"], false, "{write} must be refused");
        }
        let count = call(
            &fake,
            json!({ "token": "t0k", "op": "sql", "query": "SELECT count(*) FROM setting" }),
        );
        assert_eq!(count["value"]["rows"], json!([[2]]));
    }

    #[test]
    fn unknown_ops_and_missing_fields_are_errors() {
        let (_dir, fake) = fake();
        assert_eq!(
            call(&fake, json!({ "token": "t0k", "op": "format_disk" }))["error"],
            "unknown op `format_disk`"
        );
        assert_eq!(
            call(&fake, json!({ "token": "t0k", "op": "eval" }))["error"],
            "missing string field `js`"
        );
    }

    #[test]
    fn the_wrapper_reports_back_under_its_id() {
        let script = wrap(42, "return 1;");
        assert!(script.contains(r#"emit("devctl:reply", Object.assign({ id: 42 }"#));
        assert!(script.contains("return 1;"));
        assert_eq!(
            timeout_of(&json!({ "timeout_ms": 999_999_999 })),
            MAX_TIMEOUT
        );
        assert_eq!(timeout_of(&json!({})), DEFAULT_TIMEOUT);
    }
}
