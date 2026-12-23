pub(crate) mod problems;
pub(crate) mod reports;
pub(crate) mod sharing;
pub(crate) mod usage;

use std::future::Future;
use tokio::sync::watch;

/// A setting to store.
type Row = (&'static str, String);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a kind is shared. The generation changes whenever something made
/// before must not be sent after, even if the kind is on again by then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Signal {
    on: bool,
    generation: u32,
}

struct Switch(watch::Sender<Signal>);

impl Switch {
    fn new(on: bool) -> Self {
        Self(watch::channel(Signal { on, generation: 0 }).0)
    }

    fn now(&self) -> Signal {
        *self.0.borrow()
    }

    fn set(&self, on: bool) {
        if self.now().on != on {
            self.renew(on);
        }
    }

    /// Cancels what is in flight, whether or not the kind stays on.
    fn renew(&self, on: bool) {
        self.0.send_modify(|signal| {
            *signal = Signal {
                on,
                generation: signal.generation.wrapping_add(1),
            }
        });
    }

    fn subscribe(&self) -> watch::Receiver<Signal> {
        self.0.subscribe()
    }
}

/// Send what was made under `made_under` only while that still holds, and drop
/// the request the moment it does not.
async fn while_unchanged<T>(
    switch: &Switch,
    made_under: Signal,
    request: impl Future<Output = T>,
) -> Option<T> {
    let mut signal = switch.subscribe();
    if *signal.borrow_and_update() != made_under || !made_under.on {
        return None;
    }
    tokio::select! {
        biased;
        _ = signal.changed() => None,
        answer = request => Some(answer),
    }
}

/// 32 bytes from 64 hex characters, or nothing.
fn key_from_hex(text: &str) -> Option<[u8; 32]> {
    let mut key = [0u8; 32];
    if text.len() != 64 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}
