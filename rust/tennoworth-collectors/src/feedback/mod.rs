//! The private feedback inbox: reports a player reviewed and chose to send.
//! Its contract, retention and commands are in docs/feedback-inbox.md. It has
//! no read route: only the maintainer commands in `cli` read it back.

pub mod cli;
pub mod contract;
pub mod store;
#[cfg(test)]
mod tests;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use jiff::Timestamp;
use std::{
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

pub use store::Store;

pub const REQUESTS_PER_WINDOW: u32 = 5;
const MAX_BODY: usize = 5 * 512 * 1024;
/// A whole-window picture takes a while on a slow upload.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(30);
const UPLOADS_AT_ONCE: usize = 8;
const STALE_AFTER_SECS: i64 = 120;

pub struct Collector {
    store: Mutex<Store>,
    gate: crate::gate::Gate,
    clock: fn() -> Timestamp,
    last_tick: AtomicI64,
}

impl crate::gate::Gated for Collector {
    fn gate(&self) -> &crate::gate::Gate {
        &self.gate
    }
}

impl Collector {
    pub fn new(store: Store) -> Arc<Self> {
        Self::with(store, REQUESTS_PER_WINDOW, Timestamp::now)
    }

    pub fn with(store: Store, limit_per_window: u32, clock: fn() -> Timestamp) -> Arc<Self> {
        Arc::new(Self {
            store: Mutex::new(store),
            gate: crate::gate::Gate::with_uploads(
                limit_per_window,
                UPLOADS_AT_ONCE,
                UPLOAD_TIMEOUT,
            ),
            clock,
            last_tick: AtomicI64::new(i64::MIN),
        })
    }

    pub fn tick(&self) -> anyhow::Result<()> {
        let now = (self.clock)();
        self.store
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?
            .tick(now)?;
        self.last_tick.store(now.as_second(), Ordering::Relaxed);
        Ok(())
    }

    fn nearly_full(&self) -> Option<bool> {
        self.store.lock().ok()?.nearly_full().ok()
    }

    fn accept(&self, report: contract::Report) -> Result<(), StatusCode> {
        let report = contract::validate(report).map_err(|_| StatusCode::BAD_REQUEST)?;
        self.store
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .accept(&report, (self.clock)())
    }
}

pub fn router(state: Arc<Collector>) -> Router {
    let public = Router::new()
        .route("/api/feedback/report", post(receive))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::gate::admit::<Collector>,
        ));
    let unmetered = Router::new()
        .route("/health", get(health))
        .route("/room", get(room));
    public.merge(unmetered).with_state(state)
}

async fn receive(
    State(state): State<Arc<Collector>>,
    payload: Result<Json<contract::Report>, JsonRejection>,
) -> StatusCode {
    let report = match payload {
        Ok(Json(report)) => report,
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return StatusCode::PAYLOAD_TOO_LARGE
        }
        Err(_) => return StatusCode::BAD_REQUEST,
    };
    match tokio::task::spawn_blocking(move || state.accept(report)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT,
        Ok(Err(status)) => status,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// For the monitor on the host; the proxy does not pass it on.
async fn room(State(state): State<Arc<Collector>>) -> StatusCode {
    let nearly_full = tokio::task::spawn_blocking(move || state.nearly_full()).await;
    match nearly_full {
        Ok(Some(false)) => StatusCode::NO_CONTENT,
        Ok(Some(true)) => StatusCode::INSUFFICIENT_STORAGE,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn health(State(state): State<Arc<Collector>>) -> StatusCode {
    let last = state.last_tick.load(Ordering::Relaxed);
    let age = (state.clock)().as_second().saturating_sub(last);
    if (0..=STALE_AFTER_SECS).contains(&age) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}
