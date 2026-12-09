//! EE.log trade detection - the game's own log, read-only, tailed.
//!
//! When a trade completes, Warframe writes the confirmation dialog it showed
//! ("Are you sure you want to accept this trade? You are offering: … and will
//! receive from <partner> the following: …") and, on success, "The trade was
//! successful!". Reading those two lines is enough to know exactly what was
//! sold, to whom, for how much - the ground truth a profit ledger needs and
//! the trigger a "close the WFM listing I just sold" automation needs. It is
//! a plain file read; nothing is injected and nothing touches the process.
//!
//! Layout: [`parse_trade_dialog`] and [`TradeMachine`] are pure and tested
//! against captured line shapes; [`locate_log`] knows the Windows and
//! Steam/Proton paths; [`tail_forever_with_lines`] is the loop that polls the file
//! and hands confirmed trades to a callback.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use crate::contracts::trading::{LogPosition, TradeEvent, TradeItem};

fn file_position(file: &mut std::fs::File) -> Option<LogPosition> {
    let meta = file.metadata().ok()?;
    // The startup timestamp identifies a game session across copies/replays.
    // File birth time cannot: replacing the same log would recount its trades.
    if meta.len() < 4096 {
        return None;
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut prefix = [0u8; 4096];
    file.read_exact(&mut prefix).ok()?;
    if !String::from_utf8_lossy(&prefix)
        .lines()
        .any(|line| line.contains("Sys [Diag]: Current time:") && line.contains("[UTC:"))
    {
        return None;
    }
    Some(LogPosition {
        session: wfm_trading::identity::local_fingerprint("tennoworth-eelog-v1", &prefix),
        start: meta.len(),
        end: meta.len(),
        observed_after: crate::services::unix_now(),
    })
}

pub fn log_position(path: &Path) -> Option<LogPosition> {
    file_position(&mut std::fs::File::open(path).ok()?)
}

/// When the game that writes `path` started, in unix seconds, from the UTC
/// time in its startup header. Log timestamps count seconds from about then.
fn started_utc(path: &Path) -> Option<i64> {
    let mut prefix = Vec::with_capacity(4096);
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_end(&mut prefix)
        .ok()?;
    String::from_utf8_lossy(&prefix)
        .lines()
        .filter(|line| line.contains("Sys [Diag]: Current time:"))
        .find_map(parse_utc_header)
}

/// The unix time in a header line's `[UTC: Fri Dec  4 15:48:12 2026]`.
fn parse_utc_header(line: &str) -> Option<i64> {
    let (_, utc) = line.split_once("[UTC: ")?;
    let (utc, _) = utc.split_once(']')?;
    let mut parts = utc.split_whitespace().skip(1);
    let month_name = parts.next()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == month_name)? as i64
        + 1;
    let day: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts.next()?.split(':').map(|n| n.parse::<i64>().ok());
    let (h, m, sec) = (clock.next()??, clock.next()??, clock.next()??);
    let year: i64 = parts.next()?.parse().ok()?;
    if !(1..=31).contains(&day) || h > 23 || m > 59 || sec > 60 {
        return None;
    }
    // Days from 1970-01-01 to the date, by the proleptic Gregorian calendar.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + sec)
}

/// A line's timestamp, in ms since the game started.
fn line_stamp_ms(line: &str) -> Option<u64> {
    let stamp: f64 = line.split_whitespace().next()?.parse().ok()?;
    (stamp.is_finite() && stamp >= 0.0).then_some((stamp * 1000.0) as u64)
}

/// What the log said before the app started that may still matter now,
/// handed on once when the replay ends. The log may be from a game session
/// that is already over, so the receiver decides how much of it applies.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Earlier {
    /// The latest `Logged in` line.
    pub login: Option<String>,
    /// When the log last showed a fusion confirmed, in unix seconds: only a
    /// fusion moves a copy between ranks.
    pub fused_at: Option<i64>,
    /// The trade dialog still open where the log ended, not yet confirmed:
    /// what the player may be about to accept.
    pub offer: Option<TradeEvent>,
}

/// Reading the part of the log written before the app started. Trades in it go
/// to the ledger only, timed by the log. Of the lines that describe the game,
/// the latest language reaches `on_line` and the rest goes to `on_earlier`,
/// once, when it is over.
struct Replay {
    /// Where the log ended when the app started; 0 once the replay is over.
    until: u64,
    /// When the game started, in unix seconds.
    started: i64,
    /// The latest timestamp read, in ms since the game started.
    log_ms: u64,
    /// The latest language line: trade recording depends on it.
    language: Option<String>,
    earlier: Earlier,
}

impl Replay {
    fn none() -> Self {
        Self {
            until: 0,
            started: 0,
            log_ms: 0,
            language: None,
            earlier: Earlier::default(),
        }
    }

    fn covers(&self, beginning: u64) -> bool {
        beginning < self.until
    }

    fn read(&mut self, line: &str) {
        use super::signals::GameSignal;
        if let Some(ms) = line_stamp_ms(line) {
            self.log_ms = ms;
        }
        match super::signals::classify(line) {
            Some(GameSignal::Language(_)) => self.language = Some(line.to_string()),
            Some(GameSignal::LoggedIn(_)) => self.earlier.login = Some(line.to_string()),
            Some(GameSignal::FusionConfirmed) => {
                self.earlier.fused_at = Some(self.written_at());
            }
            _ => {}
        }
    }

    /// When the line just read was written, in unix seconds.
    fn written_at(&self) -> i64 {
        self.started + (self.log_ms / 1000) as i64
    }

    /// End the replay at app clock `now_ms`, handing its language to
    /// `on_line` and the rest to `on_earlier`. Returns what to add to the app
    /// clock to keep the dialog machine in the log's time.
    fn finish(
        &mut self,
        now_ms: u64,
        machine: &mut TradeMachine,
        on_line: &mut impl FnMut(&str),
        on_earlier: &mut impl FnMut(Earlier),
    ) -> u64 {
        self.until = 0;
        if let Some(line) = self.language.take() {
            on_line(&line);
        }
        let mut earlier = std::mem::take(&mut self.earlier);
        earlier.offer = machine.replayed(self.log_ms);
        on_earlier(earlier);
        self.log_ms.saturating_sub(now_ms)
    }
}

pub const DIALOG_START: &str = "Are you sure you want to accept this trade?";
pub const TRADE_SUCCESS: &str = "The trade was successful!";
/// A dialog that neither succeeds nor sees its window close within this is
/// discarded. A dialog ends on the window closing or the next dialog; this is
/// only the fallback for when an update drops the close line, long enough
/// that a player who looks away before confirming still has the trade
/// recorded.
pub const DIALOG_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The player pressed OK on the open dialog. Also written for the OK on the
/// success message, by which time no dialog is pending.
pub const DIALOG_CONFIRMED: &str = "Dialog::SendResult(4)";
/// The trade window closing. A debug line, so the timeout above still applies
/// when an update drops it.
pub const TRADE_WINDOW_CLOSED: &str = "Trade.lua: DBG: HudVis 0";
/// How long a dialog outlives the trade window closing. In a sampled trade
/// the success line came before the close, but a pending dialog is only
/// dropped once no success line followed the close either, so the two lines
/// arriving in either order still record the trade.
pub const CLOSE_GRACE: Duration = Duration::from_secs(10);

/// Platform glyphs the game appends to names (PC/PSN/XBOX/NSW/iOS markers
/// live in the Private Use Area) - stripped so partner/item names compare.
fn strip_glyphs(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !('\u{e000}'..='\u{f8ff}').contains(c) && !('\u{f0000}'..='\u{ffffd}').contains(c)
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// A line the log framework itself wrote (`123.456 Sys [Info]: …`) - must
/// never be read as an item name when it interleaves with a dialog dump.
fn is_framework_line(line: &str) -> bool {
    let t = line.trim_start();
    let mut it = t.splitn(2, ' ');
    let stamp = it.next().unwrap_or("");
    let rest = it.next().unwrap_or("");
    stamp.parse::<f64>().is_ok()
        && (rest.contains("[Info]") || rest.contains("[Error]") || rest.contains("[Warning]"))
}

/// A chat line: what the player typed to someone, or received. The log
/// carries whispers as `IRC out: PRIVMSG <name> :<text>`, sometimes on a bare
/// line with no timestamp. Nothing here needs chat text, and no listener may
/// see it, so these lines are dropped before the trade reader and before any
/// subscriber.
pub fn is_private_chat(line: &str) -> bool {
    line.contains("IRC out:") || line.contains("IRC in:") || line.contains("PRIVMSG")
}

/// `text` without its chat lines ([`is_private_chat`]).
fn without_private_chat(text: &str) -> String {
    text.lines()
        .filter(|line| !is_private_chat(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Cut a `, leftItem=/Menu/…` or `title=` argument tail glued to the last
/// item line of a single-line dialog dump.
#[allow(
    clippy::string_slice,
    reason = "every bound comes from an ASCII marker returned by find and is a UTF-8 boundary"
)]
fn strip_arg_tail(line: &str) -> &str {
    let mut end = line.len();
    for key in [
        ", leftItem=",
        " leftItem=",
        ", rightItem=",
        " rightItem=",
        ", title=",
        " title=",
    ] {
        if let Some(i) = line.find(key) {
            end = end.min(i);
        }
    }
    &line[..end]
}

/// One side of the dialog: item lines and the plat total among them.
fn parse_item_block(block: &str, direction: &str) -> (Vec<TradeItem>, i64) {
    let mut plat = 0i64;
    let mut items: Vec<TradeItem> = Vec::new();
    for raw in block.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("leftItem=")
            || line.starts_with("rightItem=")
            || line.starts_with("title=")
        {
            break;
        }
        if is_framework_line(line) {
            continue;
        }
        let cleaned = strip_glyphs(strip_arg_tail(line).trim_end_matches('\r'));
        if cleaned.is_empty() {
            continue;
        }
        // "Platinum" / "Platinum x 40"
        if let Some(rest) = cleaned.strip_prefix("Platinum") {
            let rest = rest.trim();
            if rest.is_empty() {
                plat += 1;
                continue;
            }
            if let Some(n) = rest
                .strip_prefix('x')
                .and_then(|n| n.trim().parse::<i64>().ok())
            {
                plat += n;
                continue;
            }
        }
        // "Name x N" for stacks; single items repeat one line each.
        let (name, qty) = match cleaned.rsplit_once(" x ") {
            Some((n, q)) if q.trim().parse::<i64>().is_ok() => {
                (n.trim().to_string(), q.trim().parse::<i64>().unwrap_or(1))
            }
            _ => (cleaned.clone(), 1),
        };
        if let Some(existing) = items.iter_mut().find(|i| i.name == name) {
            existing.qty += qty;
        } else {
            items.push(TradeItem {
                name,
                qty,
                direction: direction.into(),
            });
        }
    }
    (items, plat)
}

/// Parse a buffered dialog (one or more log lines) into a trade, or `None`
/// when the lines are not a trade dialog.
#[allow(
    clippy::string_slice,
    reason = "every bound comes from an ASCII marker returned by find and is a UTF-8 boundary"
)]
pub fn parse_trade_dialog(lines: &[String]) -> Option<TradeEvent> {
    let text = lines.join("\n");
    let start = text.find("You are offering:")?;
    let desc = &text[start..];
    let divider_re_start = desc.find("and will receive from")?;
    let after = &desc[divider_re_start + "and will receive from".len()..];
    let following = after.find("the following:")?;
    let partner = strip_glyphs(after[..following].trim());
    let offering_block = &desc["You are offering:".len()..divider_re_start];
    let receiving_block = &after[following + "the following:".len()..];

    let (mut given, plat_spent) = parse_item_block(offering_block, "given");
    let (received, plat_gained) = parse_item_block(receiving_block, "received");
    given.extend(received);

    let kind = if plat_gained > 0 && plat_spent == 0 {
        "sale"
    } else if plat_spent > 0 && plat_gained == 0 {
        "purchase"
    } else {
        "trade"
    };
    let stamp = lines
        .first()
        .and_then(|l| l.split_whitespace().next())
        .filter(|s| s.parse::<f64>().is_ok())
        .map(String::from);
    Some(TradeEvent {
        partner,
        kind: kind.into(),
        plat: plat_gained.max(plat_spent),
        items: given,
        log_stamp: stamp,
    })
}

/// Line-at-a-time state machine: buffers the dialog dump from
/// [`DIALOG_START`] until the next framework line, then emits a
/// [`TradeEvent`] when [`TRADE_SUCCESS`] follows. Time-agnostic - the caller
/// passes `now_ms` so tests don't sleep.
#[derive(Default)]
pub struct TradeMachine {
    buffer: Option<Vec<String>>,
    sealed: bool,
    started_ms: u64,
    /// When the trade window closed with a dialog still pending.
    closed_ms: Option<u64>,
    /// The player pressed OK on the pending dialog.
    confirmed: bool,
    /// The pending dialog was already handed out by [`Self::take_offer`].
    offered: bool,
    /// A confirmed dialog ended without the success line.
    lost: bool,
    /// The pending dialog's window closed before the app started, so how it
    /// ended is not news.
    decided_earlier: bool,
}

impl TradeMachine {
    pub fn new() -> Self {
        Self::default()
    }

    /// The pending dialog ended without a success line. Pressing OK and seeing
    /// no success is either the other player cancelling or a success line the
    /// log mangled, and only the second loses a trade, so it is only noted.
    fn drop_dialog(&mut self) {
        if self.buffer.take().is_some() && self.confirmed && !self.decided_earlier {
            self.lost = true;
        }
        self.decided_earlier = false;
        self.sealed = false;
        self.closed_ms = None;
        self.confirmed = false;
        self.offered = false;
    }

    /// The trade on offer, once, as soon as its dialog is complete: what the
    /// player is about to accept, before they press OK.
    pub fn take_offer(&mut self) -> Option<TradeEvent> {
        if !self.sealed || self.offered {
            return None;
        }
        let offer = parse_trade_dialog(self.buffer.as_ref()?)?;
        self.offered = true;
        Some(offer)
    }

    /// The log written before the app started has been read, up to log time
    /// `now_ms`. A dialog whose window already closed was decided then, so
    /// ending without success is not news; one confirmed with its window still
    /// open is decided live. Returns the dialog still open and not yet
    /// confirmed: the trade on offer now. Either way, nothing read so far is
    /// offered later.
    pub fn replayed(&mut self, now_ms: u64) -> Option<TradeEvent> {
        self.decided_earlier = self.closed_ms.is_some();
        let open = !self.confirmed
            && self.closed_ms.is_none()
            && now_ms.saturating_sub(self.started_ms) <= DIALOG_TIMEOUT.as_millis() as u64;
        self.take_offer().filter(|_| open)
    }

    /// Whether a dialog the player confirmed ended without success since the
    /// last call.
    pub fn take_lost(&mut self) -> bool {
        std::mem::take(&mut self.lost)
    }

    /// Feed one line; returns a confirmed trade when the success line lands.
    pub fn feed(&mut self, line: &str, now_ms: u64) -> Option<TradeEvent> {
        if let Some(closed) = self.closed_ms {
            if now_ms.saturating_sub(closed) > CLOSE_GRACE.as_millis() as u64 {
                // The window closed and no success followed: a declined or
                // cancelled trade.
                self.drop_dialog();
            }
        }
        if line.contains(TRADE_WINDOW_CLOSED) && self.buffer.is_some() && self.closed_ms.is_none() {
            self.closed_ms = Some(now_ms);
        }
        if line.contains(DIALOG_CONFIRMED) && self.buffer.is_some() {
            self.confirmed = true;
        }
        if line.contains(DIALOG_START) {
            // A completed trade closes the window, and the next one has to
            // reopen it from the trading post, far slower than the grace. So
            // a dialog replaced with no close in between did not go through:
            // the other player cancelled and the two are redoing the trade.
            if self.closed_ms.is_none() {
                self.confirmed = false;
            }
            self.drop_dialog();
            self.buffer = Some(vec![line.to_string()]);
            self.started_ms = now_ms;
            self.closed_ms = None;
            // A single-line dump already carries the whole dialog; the next
            // framework line seals a multi-line one.
            self.sealed = line.contains("leftItem=") || line.contains("rightItem=");
        } else if let Some(buf) = self.buffer.as_mut() {
            if now_ms.saturating_sub(self.started_ms) > DIALOG_TIMEOUT.as_millis() as u64 {
                self.drop_dialog();
            } else if is_framework_line(line) {
                self.sealed = true;
            } else if !self.sealed {
                buf.push(line.to_string());
                // The dialog's arguments close it. A stray line the game
                // writes before its next timestamped one must not be read as
                // an item.
                self.sealed = line.contains("leftItem=") || line.contains("rightItem=");
            }
        }
        if line.contains(TRADE_SUCCESS) {
            if let Some(buf) = self.buffer.take() {
                self.sealed = false;
                self.closed_ms = None;
                return parse_trade_dialog(&buf);
            }
        }
        None
    }
}

/// Where the game writes EE.log.
///   Windows: `%LOCALAPPDATA%\Warframe\EE.log`
///   Linux (Steam/Proton): `<library>/steamapps/compatdata/230410/pfx/drive_c/
///     users/steamuser/AppData/Local/Warframe/EE.log`, for every Steam library
///     listed in `libraryfolders.vdf` under the usual Steam roots.
/// `TENNOWORTH_EELOG` overrides everything (tests, unusual installs).
pub fn locate_log() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TENNOWORTH_EELOG") {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    #[cfg(target_os = "windows")]
    {
        let local = std::env::var("LOCALAPPDATA").ok()?;
        newest([Path::new(&local).join("Warframe").join("EE.log")])
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = wfm_trading::platform::dirs_home();
        let roots = [
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            home.join(".steam/root"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            home.join("snap/steam/common/.local/share/Steam"),
        ];
        let mut libraries: Vec<PathBuf> = Vec::new();
        for root in roots.iter() {
            if !root.is_dir() {
                continue;
            }
            libraries.push(root.clone());
            if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
                for lib in parse_steam_library_paths(&vdf) {
                    libraries.push(PathBuf::from(lib));
                }
            }
        }
        // A machine with an old Steam library or a second Proton prefix has
        // more than one log; the game writes the one changed last.
        newest(libraries.iter().map(|lib| proton_log_path(lib)))
    }
}

/// The most recently written of `paths` that exist.
fn newest(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths
        .into_iter()
        .filter_map(|path| {
            let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
            Some((meta.modified().unwrap_or(std::time::UNIX_EPOCH), path))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

/// Steam/Proton library layout, used by the non-Windows EE.log discovery.
/// `test` keeps it compiled on Windows, where only its unit test refers to it.
#[cfg(any(not(target_os = "windows"), test))]
pub fn proton_log_path(steam_library: &Path) -> PathBuf {
    steam_library.join(
        "steamapps/compatdata/230410/pfx/drive_c/users/steamuser/AppData/Local/Warframe/EE.log",
    )
}

/// `"path"  "/mnt/games/SteamLibrary"` lines out of libraryfolders.vdf.
/// `test` keeps it compiled on Windows, where only its unit test refers to it.
#[cfg(any(not(target_os = "windows"), test))]
#[allow(
    clippy::string_slice,
    reason = "the ASCII path marker length is always a UTF-8 boundary"
)]
pub fn parse_steam_library_paths(vdf: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let t = line.trim();
        if !t.starts_with("\"path\"") {
            continue;
        }
        let rest = t["\"path\"".len()..].trim();
        let val = rest.trim_matches('"').replace("\\\\", "\\");
        if !val.is_empty() && !out.contains(&val) {
            out.push(val);
        }
    }
    out
}

/// Why the tailer could not account for a stretch of the log.
///
/// The callers do not all want the same thing from a gap: the allowance logic
/// treats every kind as "stop certifying the tracked figure", while the recording
/// health only reports the kinds that mean trades are going unread. Rotation is
/// the ordinary case - the game rewriting its own log - and reporting it as a
/// fault would leave the ledger surface permanently warning about normal play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapKind {
    /// The log could not be opened, positioned, sought, or decoded, or it grew
    /// past what one poll will buffer. Trades may be happening unobserved.
    Io,
    /// A completed trade the machine could not parse. The log says a trade
    /// happened and we have no record of its contents.
    Unrecognized,
    /// The log was replaced or truncated and re-read from the start. Ordinary.
    Rotated,
    /// The player confirmed a trade and the log never said it succeeded: the
    /// other player cancelled, or the success line was mangled. The log
    /// itself reads fine.
    Unconfirmed,
}

impl GapKind {
    /// Whether this gap means trades may be going unread.
    pub fn is_unread(self) -> bool {
        !matches!(self, Self::Rotated | Self::Unconfirmed)
    }

    /// What to tell the user, or `None` for a gap they need not know about.
    pub fn explanation(self) -> Option<&'static str> {
        match self {
            Self::Io => Some("the game log could not be read"),
            Self::Unrecognized => Some("a completed trade in the game log could not be read"),
            Self::Rotated | Self::Unconfirmed => None,
        }
    }
}

/// Tail `path` forever, polling every `poll`, and handle truncation (game
/// restart writes a fresh file) by re-seeking to 0. A log the game was already
/// writing when this started is first read from its beginning: its trades go
/// to `on_trade` marked as replayed, never to be announced, and of its lines
/// only the latest language reaches `on_line`; what else still matters goes
/// to `on_earlier` ([`Earlier`]) when it is over. `on_trade` reports
/// whether the ledger accepted a trade. Each stretch the tailer
/// could not account for goes to `on_gap` with the reason. After a gap that
/// left the log unreadable, the first poll that reads it again calls
/// `on_readable`.
/// Blocking - run on its own thread.
#[allow(
    clippy::too_many_arguments,
    reason = "one callback per kind of news the log carries; a struct of closures would only rename them"
)]
pub fn tail_forever_with_lines(
    path: &Path,
    poll: Duration,
    on_line: impl FnMut(&str),
    on_offer: impl FnMut(TradeEvent),
    on_trade: impl FnMut(TradeEvent, LogPosition, bool) -> bool,
    on_gap: impl FnMut(GapKind),
    on_readable: impl FnMut(),
    on_earlier: impl FnMut(Earlier),
) {
    let start = std::time::Instant::now();
    tail_with_ticks(
        path,
        || {
            std::thread::sleep(poll);
            Some((
                start.elapsed().as_millis() as u64,
                crate::services::unix_now(),
            ))
        },
        on_line,
        on_offer,
        on_trade,
        on_gap,
        on_readable,
        on_earlier,
    );
}

/// The tailer loop with its tick source injected: the production entry point
/// supplies a sleeping tick and the real clock, and a test supplies a finite
/// script of clock readings and file appends. A tick that returns `None` ends the
/// otherwise-forever loop, which is what keeps a broken retry a failure rather
/// than a hang.
#[allow(
    clippy::too_many_arguments,
    reason = "one callback per kind of news the log carries; a struct of closures would only rename them"
)]
fn tail_with_ticks(
    path: &Path,
    mut next_tick: impl FnMut() -> Option<(u64, i64)>,
    mut on_line: impl FnMut(&str),
    mut on_offer: impl FnMut(TradeEvent),
    mut on_trade: impl FnMut(TradeEvent, LogPosition, bool) -> bool,
    mut on_gap: impl FnMut(GapKind),
    mut on_readable: impl FnMut(),
    mut on_earlier: impl FnMut(Earlier),
) {
    let mut machine = TradeMachine::new();
    let initial = log_position(path);
    let mut fallback_session = wfm_trading::identity::random_token(16);
    let mut offset = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    // A game already running when the app started: read what its log holds
    // first. Only an identified log is replayed, since the ledger tells a
    // replayed trade from a recorded one by the log's identity.
    let mut replay = Replay::none();
    if let Some(started) = initial.as_ref().and_then(|_| started_utc(path)) {
        replay = Replay {
            until: offset,
            started,
            ..Replay::none()
        };
        offset = 0;
    }
    let mut clock_base = 0u64;
    let mut session = initial
        .map(|p| p.session)
        .unwrap_or_else(|| fallback_session.clone());
    let mut remainder = Vec::new();
    let mut line_offset = offset;
    let mut dialog_start = offset;
    let mut observed_after = crate::services::unix_now();
    let mut dialog_observed_after = observed_after;
    // Trades the ledger has not yet accepted, oldest first. A refused trade is
    // held here and re-offered each poll, and every later trade queues behind
    // it, so none is recorded ahead of an earlier one. Holding the parsed event
    // instead of rewinding the read keeps `on_line` live: the overlay behind it
    // must keep seeing the log while the ledger is down, and its consumer counts
    // slot markers, so no line may reach it twice.
    let mut held: std::collections::VecDeque<(TradeEvent, LogPosition, bool)> =
        std::collections::VecDeque::new();
    // Set by a gap that left the log unreadable, so the next clean read can
    // withdraw the warning it raised.
    let mut unreadable = false;
    while let Some((now_ms, now)) = next_tick() {
        while let Some((trade, position, replayed)) = held.pop_front() {
            if !on_trade(trade.clone(), position.clone(), replayed) {
                held.push_front((trade, position, replayed));
                break;
            }
        }
        let Ok(mut file) = std::fs::File::open(path) else {
            on_gap(GapKind::Io);
            unreadable = true;
            continue;
        };
        // An unidentifiable log is still read, but it is a gap on every poll;
        // reporting recovery in the same poll would flap the warning 4x a second.
        let mut identified = true;
        let position = match file_position(&mut file) {
            Some(position) => position,
            None => {
                on_gap(GapKind::Io);
                unreadable = true;
                identified = false;
                let Ok(meta) = file.metadata() else { continue };
                if meta.len() < offset {
                    fallback_session = wfm_trading::identity::random_token(16);
                }
                LogPosition {
                    session: fallback_session.clone(),
                    start: meta.len(),
                    end: meta.len(),
                    observed_after: now,
                }
            }
        };
        // Unrecognized startup headers still feed the ledger/overlay, but
        // scan_boundary cannot certify their accounting identity.
        let gained_identity = session == fallback_session && position.session != fallback_session;
        if position.end < offset || (session != position.session && !gained_identity) {
            on_gap(GapKind::Rotated);
            offset = 0;
            line_offset = 0;
            remainder.clear();
            machine = TradeMachine::new();
            // A new game writes its own language and login as it starts.
            replay = Replay::none();
        }
        session = position.session.clone();
        if position.end == offset {
            if remainder.is_empty() {
                observed_after = now;
            }
            if identified && std::mem::take(&mut unreadable) {
                on_readable();
            }
            continue;
        }
        if file.seek(SeekFrom::Start(offset)).is_err() {
            on_gap(GapKind::Io);
            unreadable = true;
            continue;
        }
        let mut buf = Vec::new();
        if file.take(1024 * 1024).read_to_end(&mut buf).is_err() {
            on_gap(GapKind::Io);
            unreadable = true;
            continue;
        }
        if identified && std::mem::take(&mut unreadable) {
            on_readable();
        }
        offset += buf.len() as u64;
        remainder.extend_from_slice(&buf);
        let complete_upto = remainder
            .iter()
            .rposition(|b| *b == b'\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let complete: Vec<u8> = remainder.drain(..complete_upto).collect();
        for raw in complete.split_inclusive(|b| *b == b'\n') {
            let beginning = line_offset;
            line_offset += raw.len() as u64;
            if replay.until > 0 && !replay.covers(beginning) {
                clock_base = replay.finish(now_ms, &mut machine, &mut on_line, &mut on_earlier);
            }
            let replaying = replay.covers(beginning);
            let Ok(line) = std::str::from_utf8(raw) else {
                if !replaying {
                    on_gap(GapKind::Io);
                }
                machine = TradeMachine::new();
                continue;
            };
            let line = line.trim_end_matches(['\r', '\n']);
            if is_private_chat(line) {
                continue;
            }
            // Earlier lines are read in the log's own time; live ones in the
            // app's, carried on from where the log left off.
            let machine_now = if replaying {
                replay.read(line);
                replay.log_ms
            } else {
                on_line(line);
                now_ms + clock_base
            };
            if line.contains(DIALOG_START) {
                dialog_start = beginning;
                dialog_observed_after = match replaying {
                    true => replay.written_at(),
                    false => observed_after,
                };
            }
            if let Some(t) = machine.feed(line, machine_now) {
                let trade_position = LogPosition {
                    session: position.session.clone(),
                    start: dialog_start,
                    end: line_offset,
                    observed_after: dialog_observed_after,
                };
                if !held.is_empty() || !on_trade(t.clone(), trade_position.clone(), replaying) {
                    held.push_back((t, trade_position, replaying));
                }
            } else if line.contains(TRADE_SUCCESS) && !replaying {
                on_gap(GapKind::Unrecognized);
            }
            // A dialog read before the app started is offered, if still open,
            // when the replay ends; one confirmed and lost then is past acting
            // on.
            if let Some(offer) = (!replaying).then(|| machine.take_offer()).flatten() {
                on_offer(offer);
            }
            if machine.take_lost() && !replaying {
                on_gap(GapKind::Unconfirmed);
            }
        }
        if replay.until > 0 && !replay.covers(line_offset) {
            clock_base = replay.finish(now_ms, &mut machine, &mut on_line, &mut on_earlier);
        }
        if remainder.len() > 256 * 1024 {
            on_gap(GapKind::Io);
            remainder.clear();
            line_offset = offset;
            machine = TradeMachine::new();
        }
        // Do not advance the time bound while draining a backlog or retaining
        // a partial line: those bytes may predate a scan or the UTC reset.
        if offset >= position.end && remainder.is_empty() {
            observed_after = now;
        }
    }
}

/// Poll a bounded snapshot independently from the streaming tailer's offset.
/// Proton can replace EE.log and leave a long-lived offset past new events.
pub fn watch_recent_text(path: &Path, poll: Duration, mut on_text: impl FnMut(&str)) {
    const WINDOW: u64 = 128 * 1024;
    let mut previous = None;
    loop {
        std::thread::sleep(poll);
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        let signature = (meta.len(), meta.modified().ok());
        if previous.as_ref() == Some(&signature) {
            continue;
        }
        previous = Some(signature);
        let Ok(mut file) = std::fs::File::open(path) else {
            continue;
        };
        let start = meta.len().saturating_sub(WINDOW);
        if file.seek(SeekFrom::Start(start)).is_err() {
            continue;
        }
        let mut bytes = Vec::with_capacity((meta.len() - start) as usize);
        if file.read_to_end(&mut bytes).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let text = if start > 0 {
            text.split_once('\n').map(|(_, rest)| rest).unwrap_or("")
        } else {
            &text
        };
        on_text(&without_private_chat(text));
    }
}

#[cfg(test)]
mod tests {
    /// Rotation is the game rewriting its own log, which happens on every
    /// restart. Treating it as an unread stretch would leave the ledger warning
    /// about ordinary play, so the kind has to carry the distinction rather than
    /// every gap looking alike to the caller.
    #[test]
    fn only_the_gaps_that_lose_trades_count_as_unread() {
        assert!(!GapKind::Rotated.is_unread());
        assert_eq!(GapKind::Rotated.explanation(), None);
        // A confirmed trade that never completed is noted, but the log reads
        // fine: it must not leave a recording warning on screen.
        assert!(!GapKind::Unconfirmed.is_unread());

        for kind in [GapKind::Io, GapKind::Unrecognized] {
            assert!(kind.is_unread());
            assert!(
                kind.explanation().is_some(),
                "an unread gap needs copy the user can act on"
            );
        }
    }

    use super::*;

    #[test]
    fn log_identity_is_stable_on_append_and_changes_when_the_prefix_is_replaced() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!(
            "eelog-position-{}",
            wfm_trading::identity::random_token(12)
        ));
        let header = "0.1 Sys [Diag]: Current time: Mon Sep 7 10:00:00 2026 [UTC: Mon Sep 7 09:00:00 2026]\n";
        let content = format!("{header}{}", "a".repeat(4096));
        std::fs::write(&path, content.as_bytes()).unwrap();
        let first = log_position(&path).unwrap();
        let copied = path.with_extension("copied");
        std::fs::copy(&path, &copied).unwrap();
        assert_eq!(
            log_position(&copied).unwrap().session,
            first.session,
            "a copied log is the same game session"
        );
        std::fs::remove_file(copied).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all("\nTrade ✓\n".as_bytes()).unwrap();
        drop(file);
        let appended = log_position(&path).unwrap();
        assert_eq!(first.session, appended.session);
        assert!(appended.end > first.end);
        std::fs::write(
            &path,
            format!(
                "{}{}",
                header
                    .replace("10:00:00", "11:00:00")
                    .replace("09:00:00", "10:00:00"),
                "b".repeat(8192)
            ),
        )
        .unwrap();
        let replaced = log_position(&path).unwrap();
        assert_ne!(
            appended.session, replaced.session,
            "replacement can be larger than the previous offset"
        );
        std::fs::write(&path, b"short").unwrap();
        assert!(log_position(&path).is_none());
        std::fs::write(&path, vec![b'x'; 4096]).unwrap();
        assert!(
            log_position(&path).is_none(),
            "no identifiable startup header"
        );
        std::fs::remove_file(path).unwrap();
    }

    fn dialog_single_line() -> String {
        // Real shape: one framework line carrying the whole dialog dump with
        // the Dialog args glued on the end.
        "1234.567 Sys [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade?\nYou are offering:\nPrimed Flow\nLith C5 Relic x 3\nand will receive from SomeTenno\u{e000} the following:\nPlatinum x 45, leftItem=/Menu/Confirm_Item_Ok)".to_string()
    }

    #[test]
    fn parses_a_sale_with_stacks_and_platform_glyph_on_the_partner() {
        let t = parse_trade_dialog(&[dialog_single_line()]).unwrap();
        assert_eq!(t.partner, "SomeTenno");
        assert_eq!(t.kind, "sale");
        assert_eq!(t.plat, 45);
        assert_eq!(t.log_stamp.as_deref(), Some("1234.567"));
        assert_eq!(
            t.items,
            vec![
                TradeItem {
                    name: "Primed Flow".into(),
                    qty: 1,
                    direction: "given".into()
                },
                TradeItem {
                    name: "Lith C5 Relic".into(),
                    qty: 3,
                    direction: "given".into()
                },
            ]
        );
    }

    #[test]
    fn parses_a_purchase_and_a_mixed_trade() {
        let lines = vec![
            "10.0 Sys [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade?".to_string(),
            "You are offering:".into(),
            "Platinum x 20".into(),
            "and will receive from Buyer the following:".into(),
            "Ash Prime Blueprint".into(),
            "Ash Prime Blueprint".into(),
            ", leftItem=/Menu/Confirm_Item_Ok)".into(),
        ];
        let t = parse_trade_dialog(&lines).unwrap();
        assert_eq!(t.kind, "purchase");
        assert_eq!(t.plat, 20);
        assert_eq!(
            t.items,
            vec![TradeItem {
                name: "Ash Prime Blueprint".into(),
                qty: 2,
                direction: "received".into()
            }]
        );

        let lines = vec![
            "10.0 Sys [Info]: …CreateOkCancel(description=Are you sure you want to accept this trade?".to_string(),
            "You are offering:".into(),
            "Primed Flow".into(),
            "and will receive from Other the following:".into(),
            "Primed Continuity".into(),
        ];
        let t = parse_trade_dialog(&lines).unwrap();
        assert_eq!(t.kind, "trade");
        assert_eq!(t.plat, 0);
        assert_eq!(t.items.len(), 2);
    }

    #[test]
    fn framework_lines_leaking_into_a_multiline_dialog_are_ignored() {
        let lines = vec![
            "10.0 Sys [Info]: …(description=Are you sure you want to accept this trade?"
                .to_string(),
            "You are offering:".into(),
            "Primed Flow".into(),
            "10.5 Net [Info]: some unrelated chatter".into(),
            "and will receive from Buyer the following:".into(),
            "Platinum x 30".into(),
        ];
        let t = parse_trade_dialog(&lines).unwrap();
        assert_eq!(t.items.len(), 1);
        assert_eq!(t.plat, 30);
    }

    #[test]
    fn not_a_trade_dialog_is_none() {
        assert!(parse_trade_dialog(&[
            "10.0 Sys [Info]: Dialog: Are you sure you want to sell this item?".to_string()
        ])
        .is_none());
    }

    #[test]
    fn machine_emits_only_after_the_success_line_and_resets() {
        let mut m = TradeMachine::new();
        assert!(m.feed(&dialog_single_line(), 0).is_none());
        assert!(m.feed("1235.0 Sys [Info]: something else", 100).is_none());
        let t = m
            .feed("1236.0 Sys [Info]: The trade was successful!", 200)
            .unwrap();
        assert_eq!(t.plat, 45);
        // A second success line without a new dialog is nothing.
        assert!(m
            .feed("1237.0 Sys [Info]: The trade was successful!", 300)
            .is_none());
    }

    #[test]
    fn machine_buffers_multiline_dialogs_until_the_next_framework_line() {
        let mut m = TradeMachine::new();
        m.feed(
            "10.0 Sys [Info]: …(description=Are you sure you want to accept this trade?",
            0,
        );
        m.feed("You are offering:", 0);
        m.feed("Primed Flow", 0);
        m.feed("and will receive from Buyer the following:", 0);
        m.feed("Platinum x 30", 0);
        m.feed("11.0 Sys [Info]: seals the dialog", 0);
        m.feed("this line must NOT become an item", 0);
        let t = m
            .feed("12.0 Sys [Info]: The trade was successful!", 0)
            .unwrap();
        assert_eq!(
            t.items,
            vec![TradeItem {
                name: "Primed Flow".into(),
                qty: 1,
                direction: "given".into()
            }]
        );
    }

    #[test]
    fn a_stray_line_after_the_dialog_closes_is_not_an_item() {
        // The game sometimes leaves a bare, untimestamped line between the
        // dialog's last line and its next timestamped one.
        let mut m = TradeMachine::new();
        m.feed(
            "10.0 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:",
            0,
        );
        m.feed("Longbow Sharpshot ", 0);
        m.feed("", 0);
        m.feed("and will receive from Buyer the following:", 0);
        m.feed(
            "Platinum x 6, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)",
            0,
        );
        m.feed("Sharpshot Arcane Booster", 0);
        let t = m
            .feed(
                "12.0 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)",
                0,
            )
            .unwrap();
        assert_eq!(t.plat, 6);
        assert_eq!(
            t.items,
            vec![TradeItem {
                name: "Longbow Sharpshot".into(),
                qty: 1,
                direction: "given".into()
            }]
        );
    }

    #[test]
    fn chat_lines_are_dropped_from_the_recent_text() {
        let text = "1.0 Sys [Info]: before\n2.0 Net [Info]: 3.0 Net [Info]: IRC out: PRIVMSG Buyer :hello there\nIRC out: PRIVMSG Buyer :bare\n4.0 Sys [Info]: after";
        assert_eq!(
            without_private_chat(text),
            "1.0 Sys [Info]: before\n4.0 Sys [Info]: after"
        );
    }

    #[test]
    fn a_closed_trade_window_drops_the_dialog_only_without_a_success() {
        let success = "12.0 Sys [Info]: The trade was successful!";
        let close = "11.0 Script [Info]: Trade.lua: DBG: HudVis 0";
        let grace = CLOSE_GRACE.as_millis() as u64;
        // The window closes before the success line arrives: still a trade.
        let mut m = TradeMachine::new();
        m.feed(&dialog_single_line(), 0);
        m.feed(close, 1_000);
        assert!(m.feed(success, 1_000 + grace).is_some());
        // Closed with no success within the grace: a cancelled trade, and a
        // later success line cannot pair with it.
        let mut m = TradeMachine::new();
        m.feed(&dialog_single_line(), 0);
        m.feed(close, 1_000);
        assert!(m
            .feed("13.0 Sys [Info]: later", 1_000 + grace + 1)
            .is_none());
        assert!(m.feed(success, 1_000 + grace + 2).is_none());
        // A new dialog after the close starts fresh.
        let mut m = TradeMachine::new();
        m.feed(&dialog_single_line(), 0);
        m.feed(close, 1_000);
        m.feed(&dialog_single_line(), 2_000);
        assert!(m.feed(success, 2_000 + grace + 5).is_some());
    }

    #[test]
    fn a_dialog_with_no_close_line_times_out_only_after_ten_minutes() {
        let success = "9.0 Sys [Info]: The trade was successful!";
        // Confirmed three minutes after it opened, by a player who looked
        // away: still recorded.
        let mut m = TradeMachine::new();
        m.feed(&dialog_single_line(), 0);
        assert!(m.feed(success, 3 * 60 * 1000).is_some());
        // Past the fallback, a success line belongs to some other trade whose
        // dialog was never seen, and must not pair with the stale one.
        let mut m = TradeMachine::new();
        m.feed(&dialog_single_line(), 0);
        let late = DIALOG_TIMEOUT.as_millis() as u64 + 1;
        assert!(m.feed("x", late).is_none());
        assert!(m.feed(success, late + 1).is_none());
    }

    #[test]
    fn a_dialog_is_offered_once_as_soon_as_it_is_complete() {
        let mut m = TradeMachine::new();
        assert!(m.take_offer().is_none());
        m.feed(&dialog_single_line(), 0);
        let offer = m.take_offer().expect("a single-line dialog is complete");
        assert_eq!((offer.kind.as_str(), offer.plat), ("sale", 45));
        assert!(m.take_offer().is_none(), "offered once");
        m.feed("2.0 Sys [Info]: something else", 10);
        assert!(m.take_offer().is_none());
        // A multi-line dialog is offered once its arguments close it.
        let mut m = TradeMachine::new();
        m.feed("1.0 Sys [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade?", 0);
        assert!(m.take_offer().is_none());
        m.feed("You are offering:", 1);
        m.feed("Primed Flow", 2);
        m.feed("and will receive from SomeTenno the following:", 3);
        // Already parseable, but without the platinum still to come.
        assert!(m.take_offer().is_none());
        m.feed("Platinum x 45, leftItem=/Menu/Confirm_Item_Ok)", 4);
        assert_eq!(m.take_offer().map(|o| o.plat), Some(45));
    }

    #[test]
    fn a_confirmed_dialog_that_never_succeeds_is_noted() {
        let confirm = "3.0 Script [Info]: Dialog.lua: Dialog::SendResult(4)";
        let close = "4.0 Script [Info]: Trade.lua: DBG: HudVis 0";
        let success = "5.0 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)";
        let after_grace = CLOSE_GRACE.as_millis() as u64 + 2_000;
        let run = |lines: &[(&str, u64)]| {
            let mut m = TradeMachine::new();
            m.feed(&dialog_single_line(), 0);
            let mut lost = false;
            for (line, at) in lines {
                m.feed(line, *at);
                lost |= m.take_lost();
            }
            lost
        };
        // Confirmed, then the window closed with no success.
        assert!(run(&[
            (confirm, 500),
            (close, 1_000),
            ("6.0 x", after_grace)
        ]));
        // Confirmed, the window closed, and another dialog opened before the
        // grace ran out: the first still never succeeded.
        assert!(run(&[
            (confirm, 500),
            (close, 1_000),
            (&dialog_single_line(), 2_000)
        ]));
        // Confirmed and succeeded; the OK on the success message is not a
        // confirm of anything pending.
        assert!(!run(&[
            (confirm, 500),
            (success, 600),
            (confirm, 700),
            (close, 800),
            ("6.0 x", after_grace)
        ]));
        // Never confirmed: a declined trade is nothing to note.
        assert!(!run(&[(close, 1_000), ("6.0 x", after_grace)]));
    }

    #[test]
    fn a_trade_cancelled_and_redone_in_one_window_is_not_lost() {
        // The player presses OK, the other player cancels to swap in the
        // right item, and both accept the new dialog: the window never closed,
        // so the first dialog was not a lost trade, and the redone one is the
        // trade recorded.
        let confirm = "3.0 Script [Info]: Dialog.lua: Dialog::SendResult(4)";
        let success = "5.0 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)";
        let redone = dialog_single_line().replace("Platinum x 45", "Platinum x 50");
        let mut m = TradeMachine::new();
        let mut lost = false;
        let mut traded = Vec::new();
        for (line, at) in [
            (dialog_single_line().as_str(), 0),
            (confirm, 500),
            (redone.as_str(), 20_000),
            (confirm, 21_000),
            (success, 21_500),
            (confirm, 22_000),
        ] {
            traded.extend(m.feed(line, at));
            lost |= m.take_lost();
        }
        assert!(!lost);
        assert_eq!(traded.iter().map(|t| t.plat).collect::<Vec<_>>(), [50]);
    }

    #[test]
    fn steam_library_paths_parse_from_vdf() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"/home/me/.local/share/Steam"
	}
	"1"
	{
		"path"		"/mnt/games/SteamLibrary"
	}
}
"#;
        assert_eq!(
            parse_steam_library_paths(vdf),
            vec!["/home/me/.local/share/Steam", "/mnt/games/SteamLibrary"]
        );
        assert!(proton_log_path(Path::new("/mnt/games/SteamLibrary")).ends_with("Warframe/EE.log"));
    }

    fn trade_text(n: u32, partner: &str) -> String {
        format!(
            "{n}0.0 Sys [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade?\n\
             You are offering:\n\
             Primed Flow\n\
             and will receive from {partner} the following:\n\
             Platinum x 45, leftItem=/Menu/Confirm_Item_Ok)\n\
             {n}5.0 Sys [Info]: The trade was successful!\n"
        )
    }

    #[test]
    fn the_header_gives_when_the_game_started() {
        let line = |utc: &str| format!("0.060 Sys [Diag]: Current time: x [UTC: {utc}]");
        // The real header pads a one-digit day with a second space.
        assert_eq!(
            parse_utc_header(&line("Fri Dec  4 15:48:12 2026")),
            Some(1_796_399_292)
        );
        assert_eq!(
            parse_utc_header(&line("Mon Sep 7 09:00:00 2026")),
            Some(1_788_771_600)
        );
        assert_eq!(
            parse_utc_header(&line("Thu Feb 29 23:59:59 2024")),
            Some(1_709_251_199)
        );
        assert_eq!(
            parse_utc_header(&line("Sat Jan 1 00:00:00 2000")),
            Some(946_684_800)
        );
        for broken in [
            "Fri Dez 4 15:48:12 2026",
            "Fri Dec 4 25:48:12 2026",
            "Fri Dec 4 2026",
            "",
        ] {
            assert_eq!(parse_utc_header(&line(broken)), None, "{broken}");
        }
        assert_eq!(parse_utc_header("0.060 Sys [Diag]: Current time: x"), None);
        assert_eq!(line_stamp_ms("9797.175 Script [Info]: x"), Some(9_797_175));
        assert_eq!(line_stamp_ms("You are offering:"), None);
    }

    #[test]
    fn of_several_logs_the_one_written_last_is_read() {
        let dir = std::env::temp_dir().join(format!(
            "eelog-newest-{}",
            wfm_trading::identity::random_token(12)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("old.log");
        let new = dir.join("new.log");
        for (path, age) in [(&old, 3600), (&new, 60)] {
            let file = std::fs::File::create(path).unwrap();
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
        let missing = dir.join("missing.log");
        assert_eq!(
            newest([old.clone(), missing.clone(), new.clone()]),
            Some(new.clone())
        );
        assert_eq!(newest([new.clone(), old.clone()]), Some(new));
        assert_eq!(newest([missing]), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The app started while the game was already running: what the log holds
    /// is read from its start, but only into the ledger.
    #[test]
    fn a_log_already_being_written_is_read_into_the_ledger_only() {
        use std::cell::Cell;
        use std::io::Write;

        let header = "0.060 Sys [Diag]: Current time: Fri Dec  4 15:48:12 2026 [UTC: Fri Dec  4 15:48:12 2026]\n";
        let started = 1_796_399_292;
        let earlier = format!(
            "{header}1.0 Sys [Info]: {}\n\
             2.195 Sys [Info]: Using language: _en\n\
             13.580 Sys [Info]: Logged in First_Login\n\
             14.0 Sys [Info]: Logged in Second_Login\n\
             14.5 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Applying this fusion will cost 1,000 Endo)\n\
             16.0 Script [Info]: DiegeticArtifactCards.lua: DBG: HudVis 0\n\
             {}",
            "a".repeat(4096),
            trade_text(2, "Before"),
        );
        // A dialog open when the app starts, completed after.
        let open = "30.0 Sys [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade?\nYou are offering:\nPrimed Flow\nand will receive from Spanning the following:\nPlatinum x 45, leftItem=/Menu/Confirm_Item_Ok)\n";
        let completed = format!(
            "31.0 Sys [Info]: The trade was successful!\n{}",
            trade_text(4, "After")
        );

        // `late_ms`: how long after the app started the dialog completes.
        let run = |late_ms: u64| {
            let path = std::env::temp_dir().join(format!(
                "eelog-replay-{}",
                wfm_trading::identity::random_token(12)
            ));
            std::fs::write(&path, format!("{earlier}{open}")).unwrap();
            let tick = Cell::new(0u64);
            let mut lines: Vec<String> = Vec::new();
            let mut live: Vec<String> = Vec::new();
            let mut replayed: Vec<(String, LogPosition)> = Vec::new();
            let mut gaps: Vec<GapKind> = Vec::new();
            let mut handed_on: Vec<Earlier> = Vec::new();
            tail_with_ticks(
                &path,
                || {
                    let next = tick.get() + 1;
                    tick.set(next);
                    match next {
                        1 => Some((250, 0)),
                        2 => {
                            let mut f = std::fs::OpenOptions::new()
                                .append(true)
                                .open(&path)
                                .unwrap();
                            f.write_all(completed.as_bytes()).unwrap();
                            Some((250 + late_ms, 0))
                        }
                        _ => None,
                    }
                },
                |line| lines.push(line.to_string()),
                |_| {},
                |trade, position, earlier| {
                    match earlier {
                        true => replayed.push((trade.partner, position)),
                        false => live.push(trade.partner),
                    }
                    true
                },
                |kind| gaps.push(kind),
                || {},
                |earlier| handed_on.push(earlier),
            );
            std::fs::remove_file(&path).unwrap();
            (lines, live, replayed, gaps, handed_on)
        };

        let (lines, live, replayed, gaps, handed_on) = run(500);
        // The earlier trade, timed and placed as a live read would have.
        assert_eq!(replayed.len(), 1);
        let (partner, position) = &replayed[0];
        assert_eq!(partner, "Before");
        assert_eq!(position.observed_after, started + 20);
        assert_eq!(position.end, earlier.len() as u64);
        assert_eq!(
            position.start,
            (earlier.len() - trade_text(2, "Before").len()) as u64
        );
        // The dialog open at the start completes live, then later trades.
        assert_eq!(live, ["Spanning", "After"]);
        // Of the earlier lines, only the latest language reaches the lines...
        assert_eq!(lines[0], "2.195 Sys [Info]: Using language: _en");
        assert!(!lines
            .iter()
            .any(|l| l.contains("Login") || l.contains("fusion") || l.contains("Before")));
        assert!(lines.iter().any(|l| l.contains("After")));
        assert!(gaps.is_empty(), "{gaps:?}");
        // ...and the rest is handed on once: the latest login, the last
        // fusion (not the mod station closing after it), and the dialog still
        // open.
        let [earlier] = &handed_on[..] else {
            panic!("{handed_on:?}")
        };
        assert_eq!(
            earlier.login.as_deref(),
            Some("14.0 Sys [Info]: Logged in Second_Login")
        );
        assert_eq!(earlier.fused_at, Some(started + 14));
        assert_eq!(
            earlier.offer.as_ref().map(|offer| offer.partner.as_str()),
            Some("Spanning")
        );

        // Log time carries on into the app's: a dialog opened before the app
        // started times out by the clock it was opened on.
        let (_, live, _, _, _) = run(DIALOG_TIMEOUT.as_millis() as u64 + 1_000);
        assert_eq!(live, ["After"]);
    }

    /// A trade confirmed before the app started whose window had already
    /// closed was decided then: ending without success is not news, however
    /// late a live line notices. One whose window closes after the app started
    /// is lost now.
    #[test]
    fn only_a_trade_window_closing_live_makes_an_earlier_confirmation_lost() {
        use std::cell::Cell;
        use std::io::Write;

        let header = "0.060 Sys [Diag]: Current time: x [UTC: Fri Dec  4 15:48:12 2026]\n";
        let confirmed = format!(
            "{header}1.0 Sys [Info]: {}\n\
             20.0 Sys [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade?\nYou are offering:\nPrimed Flow\nand will receive from Buyer the following:\nPlatinum x 45, leftItem=/Menu/Confirm_Item_Ok)\n\
             21.0 Sys [Info]: {DIALOG_CONFIRMED}\n",
            "a".repeat(4096),
        );
        let closed = format!("22.0 Script [Info]: {TRADE_WINDOW_CLOSED}\n");
        // `before`: the log when the app starts; `after`: lines written after,
        // the second of them well past the close grace.
        let run = |before: String, after: [String; 2]| {
            let path = std::env::temp_dir().join(format!(
                "eelog-replay-lost-{}",
                wfm_trading::identity::random_token(12)
            ));
            std::fs::write(&path, before).unwrap();
            let tick = Cell::new(0u64);
            let mut gaps: Vec<GapKind> = Vec::new();
            let mut offers = 0;
            tail_with_ticks(
                &path,
                || {
                    let next = tick.get() + 1;
                    tick.set(next);
                    if let Some(line) = (next as usize).checked_sub(2).and_then(|i| after.get(i)) {
                        let mut f = std::fs::OpenOptions::new()
                            .append(true)
                            .open(&path)
                            .unwrap();
                        f.write_all(line.as_bytes()).unwrap();
                    }
                    (next <= 3).then_some((next * 30_000, 0))
                },
                |_| {},
                |_| offers += 1,
                |_, _, _| true,
                |kind| gaps.push(kind),
                || {},
                |earlier| assert_eq!(earlier.offer, None, "a confirmed dialog is not on offer"),
            );
            std::fs::remove_file(&path).unwrap();
            assert_eq!(offers, 0);
            gaps
        };
        let later = |stamp: u32| format!("{stamp}.0 Sys [Info]: later\n");

        assert_eq!(
            run(format!("{confirmed}{closed}"), [later(30), later(60)]),
            []
        );
        assert_eq!(
            run(confirmed.clone(), [closed.clone(), later(60)]),
            [GapKind::Unconfirmed]
        );
    }

    /// An earlier trade the ledger refuses holds the live trades behind it, as
    /// a refused live trade does, and each keeps whether it was replayed.
    #[test]
    fn a_refused_earlier_trade_holds_the_live_ones_behind_it() {
        use std::cell::Cell;
        use std::io::Write;

        let header = "0.060 Sys [Diag]: Current time: x [UTC: Fri Dec  4 15:48:12 2026]\n";
        let path = std::env::temp_dir().join(format!(
            "eelog-replay-held-{}",
            wfm_trading::identity::random_token(12)
        ));
        let filler = format!("1.0 Sys [Info]: {}\n", "a".repeat(4096));
        std::fs::write(
            &path,
            format!("{header}{filler}{}", trade_text(2, "Before")),
        )
        .unwrap();
        let later = trade_text(4, "After");
        let tick = Cell::new(0u64);
        let mut offered: Vec<(String, bool)> = Vec::new();
        let mut refusals = 0;
        tail_with_ticks(
            &path,
            || {
                let next = tick.get() + 1;
                tick.set(next);
                if next == 2 {
                    let mut f = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&path)
                        .unwrap();
                    f.write_all(later.as_bytes()).unwrap();
                }
                (next <= 3).then_some((next * 250, 0))
            },
            |_| {},
            |_| {},
            |trade, _, replayed| {
                offered.push((trade.partner.clone(), replayed));
                let refuse = trade.partner == "Before" && refusals < 2;
                refusals += usize::from(refuse);
                !refuse
            },
            |_| {},
            || {},
            |_| {},
        );
        std::fs::remove_file(&path).unwrap();
        let before = ("Before".to_string(), true);
        assert_eq!(
            offered,
            [
                before.clone(),
                before.clone(),
                before,
                ("After".into(), false)
            ]
        );
    }

    /// A trade the ledger refuses must be offered again before anything later in
    /// the batch, and the retry must not replay its lines to the line consumer:
    /// the overlay behind `on_line` counts slot markers and triggers captures, so
    /// it is not idempotent.
    #[test]
    fn a_refused_trade_is_retried_before_later_trades_without_replaying_lines() {
        use std::cell::Cell;
        use std::io::Write;

        let path = std::env::temp_dir().join(format!(
            "eelog-ack-{}",
            wfm_trading::identity::random_token(12)
        ));
        let header =
            "0.1 Sys [Diag]: Current time: Mon Sep 7 10:00:00 2026 [UTC: Mon Sep 7 09:00:00 2026]\n";
        std::fs::write(&path, format!("{header}{}\n", "a".repeat(4096)).as_bytes()).unwrap();

        let lead = trade_text(1, "Lead");
        let first = trade_text(2, "First");
        let second = trade_text(3, "Second");
        let third = trade_text(4, "Third");
        let cut = third.len() / 2;
        let (third_head, third_tail) = third.split_at(cut);
        let batch = format!("{lead}{first}{second}{third_head}");

        let tick = Cell::new(0usize);
        let mut refusals = 0usize;
        let mut attempts: Vec<(usize, String, LogPosition)> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut gaps: Vec<GapKind> = Vec::new();
        let now = crate::services::unix_now();

        tail_with_ticks(
            &path,
            || {
                let next = tick.get() + 1;
                tick.set(next);
                if next > 3 {
                    return None;
                }
                let appended = match next {
                    1 => Some(batch.as_bytes()),
                    3 => Some(third_tail.as_bytes()),
                    _ => None,
                };
                if let Some(bytes) = appended {
                    let mut file = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&path)
                        .expect("append");
                    file.write_all(bytes).expect("append batch");
                }
                Some((next as u64 * 250, now))
            },
            |line| lines.push(line.to_string()),
            |_| {},
            |trade, position, _| {
                let refuse = trade.partner == "First" && refusals < 2;
                if refuse {
                    refusals += 1;
                }
                attempts.push((tick.get(), trade.partner.clone(), position));
                !refuse
            },
            |kind| gaps.push(kind),
            || {},
            |_| {},
        );

        std::fs::remove_file(&path).expect("cleanup");

        let order: Vec<(usize, &str)> = attempts
            .iter()
            .map(|(at, partner, _)| (*at, partner.as_str()))
            .collect();
        assert_eq!(
            order,
            vec![
                (1, "Lead"),
                (1, "First"),
                (2, "First"),
                (3, "First"),
                (3, "Second"),
                (3, "Third"),
            ],
            "a refused trade is re-offered before anything later in the batch"
        );

        // The retry must be the same event at the same log position: that identity
        // is what the ledger dedupes on, so offering it again cannot double-record
        // or let an old trade look newer than the scan it predates.
        let retries: Vec<&(usize, String, LogPosition)> = attempts
            .iter()
            .filter(|(_, partner, _)| partner == "First")
            .collect();
        assert_eq!(retries.len(), 3);
        assert_eq!(retries[0].2.start, retries[1].2.start);
        for pair in retries.windows(2) {
            assert_eq!(pair[0].2, pair[1].2);
        }

        // Every line reaches the consumer exactly once, retry or not.
        assert_eq!(
            lines.iter().filter(|l| l.contains(DIALOG_START)).count(),
            4,
            "each dialog line is delivered once"
        );
        assert_eq!(
            lines.iter().filter(|l| l.contains(TRADE_SUCCESS)).count(),
            4,
            "each success line is delivered once"
        );
    }

    /// While the ledger keeps refusing a trade, the log must keep reaching the
    /// line consumer. The overlay behind `on_line` hides itself on the reward
    /// close marker; a tailer that parked at the refused trade silenced it for
    /// as long as the database stayed down.
    #[test]
    fn a_trade_the_ledger_keeps_refusing_does_not_starve_the_line_consumer() {
        use std::cell::Cell;
        use std::io::Write;

        let path = std::env::temp_dir().join(format!(
            "eelog-stuck-{}",
            wfm_trading::identity::random_token(12)
        ));
        let header =
            "0.1 Sys [Diag]: Current time: Mon Sep 7 10:00:00 2026 [UTC: Mon Sep 7 09:00:00 2026]\n";
        std::fs::write(&path, header.as_bytes()).unwrap();

        let stuck = trade_text(1, "Stuck");
        let later = trade_text(2, "Later");
        let tick = Cell::new(0usize);
        let mut offered: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let now = crate::services::unix_now();

        tail_with_ticks(
            &path,
            || {
                let next = tick.get() + 1;
                tick.set(next);
                if next > 4 {
                    return None;
                }
                let appended = match next {
                    1 => Some(stuck.clone()),
                    2 => Some(
                        "30.0 Sys [Info]: after the refused trade\n31.0 Net [Info]: IRC out: PRIVMSG Buyer :hi\n"
                            .to_string(),
                    ),
                    3 => Some(later.clone()),
                    _ => None,
                };
                if let Some(text) = appended {
                    let mut file = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&path)
                        .expect("append");
                    file.write_all(text.as_bytes()).expect("append");
                }
                Some((next as u64 * 250, now))
            },
            |line| lines.push(line.to_string()),
            |_| {},
            |trade, _, _| {
                offered.push(trade.partner.clone());
                false
            },
            |_| {},
            || {},
            |_| {},
        );

        std::fs::remove_file(&path).expect("cleanup");

        assert!(
            lines.iter().any(|l| l.contains("after the refused trade")),
            "lines written after a refused trade still reach the consumer"
        );
        assert!(
            !lines.iter().any(|l| l.contains("PRIVMSG")),
            "chat never reaches the consumer: {lines:?}"
        );
        assert_eq!(
            lines.iter().filter(|l| l.contains(TRADE_SUCCESS)).count(),
            2,
            "each line is delivered once, however often the trade is retried"
        );
        assert!(
            offered.iter().all(|partner| partner == "Stuck"),
            "nothing is offered ahead of the refused trade: {offered:?}"
        );
        assert_eq!(offered.len(), 4, "the refused trade is retried every poll");
    }

    /// An unreadable log raises a warning; the tailer has to say when the log
    /// reads again, or the warning outlives the fault.
    #[test]
    fn a_log_that_reads_again_is_reported_once() {
        use std::cell::Cell;

        let path = std::env::temp_dir().join(format!(
            "eelog-readable-{}",
            wfm_trading::identity::random_token(12)
        ));
        let tick = Cell::new(0usize);
        let mut gaps: Vec<GapKind> = Vec::new();
        let readable = Cell::new(0usize);
        let now = crate::services::unix_now();

        tail_with_ticks(
            &path,
            || {
                let next = tick.get() + 1;
                tick.set(next);
                if next > 3 {
                    return None;
                }
                if next == 2 {
                    let header = "0.1 Sys [Diag]: Current time: Mon Sep 7 10:00:00 2026 [UTC: Mon Sep 7 09:00:00 2026]\n";
                    std::fs::write(&path, format!("{header}{}\n", "a".repeat(4096)))
                        .expect("create log");
                }
                Some((next as u64 * 250, now))
            },
            |_| {},
            |_| {},
            |_, _, _| true,
            |kind| gaps.push(kind),
            || readable.set(readable.get() + 1),
            |_| {},
        );

        let _ = std::fs::remove_file(&path);

        assert_eq!(gaps.first(), Some(&GapKind::Io), "the missing log is a gap");
        assert_eq!(readable.get(), 1, "recovery is reported once, not per poll");
    }

    /// A log the tailer can read but not identify is a gap on every poll. It
    /// must not also report recovery each poll, or the warning would flap.
    #[test]
    fn an_unidentified_log_does_not_report_recovery() {
        use std::cell::Cell;

        let path = std::env::temp_dir().join(format!(
            "eelog-unidentified-{}",
            wfm_trading::identity::random_token(12)
        ));
        std::fs::write(&path, "0.1 Sys [Info]: no startup header\n").unwrap();
        let tick = Cell::new(0usize);
        let mut gaps = 0usize;
        let readable = Cell::new(0usize);
        let now = crate::services::unix_now();

        tail_with_ticks(
            &path,
            || {
                let next = tick.get() + 1;
                tick.set(next);
                (next <= 3).then_some((next as u64 * 250, now))
            },
            |_| {},
            |_| {},
            |_, _, _| true,
            |_| gaps += 1,
            || readable.set(readable.get() + 1),
            |_| {},
        );

        std::fs::remove_file(&path).expect("cleanup");

        assert_eq!(gaps, 3, "every poll reports the unidentified log");
        assert_eq!(readable.get(), 0);
    }
}
