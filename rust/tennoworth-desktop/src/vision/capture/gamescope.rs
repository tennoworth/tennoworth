//! Under gamescope (Steam Gaming Mode) an X11 `GetImage` of the game returns
//! black, so gamescope writes a screenshot of the game plane when a client sets
//! a root-window property. Its control protocol's screenshot request is not
//! used: Steam imports each of those into the game's screenshot library.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use xcb::x::{ChangeProperty, GetProperty, InternAtom, PropMode, ATOM_ANY, ATOM_CARDINAL};

use super::CapturedFrame;

/// Where gamescope writes a root-property screenshot; the path is fixed.
const SCREENSHOT_PATH: &str = "/tmp/gamescope.png";
/// gamescope's `screenshot_type` for the game plane alone, without overlays.
const BASE_PLANE_ONLY: u32 = 1;
/// How long gamescope gets to write the frame; it does so on its next paint.
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(3);

/// How long a screenshot that missed the timeout is still waited for, to be
/// deleted: a capture can show other players' names.
const LATE_SCREENSHOT_WAIT: Duration = Duration::from_secs(10);
/// Between two looks for a late screenshot.
const LATE_SCREENSHOT_POLL: Duration = Duration::from_millis(250);

/// The number of the newest capture. Every capture uses the one path, so only
/// the newest may delete what is there.
static NEWEST_CAPTURE: Mutex<u64> = Mutex::new(0);

/// Deletes a screenshot gamescope finishes after its capture gave up. It stops
/// once a newer capture starts, whose own file would be at the same path.
fn discard_late(
    path: &Path,
    newest: &Mutex<u64>,
    capture: u64,
    looks: u128,
    mut wait: impl FnMut(),
) {
    for _ in 0..looks {
        {
            let newest = crate::poison::guard(newest);
            if *newest != capture || std::fs::remove_file(path).is_ok() {
                return;
            }
        }
        wait();
    }
}

pub(crate) fn capture_game() -> Result<CapturedFrame, String> {
    let (connection, screen_index) = xcb::Connection::connect(None)
        .map_err(|error| format!("capture_failed: connecting to gamescope's X server: {error}"))?;
    let root = connection
        .get_setup()
        .roots()
        .nth(screen_index as usize)
        .ok_or_else(|| "capture_failed: gamescope's X server has no screen".to_string())?
        .root();
    let request = connection
        .wait_for_reply(connection.send_request(&InternAtom {
            only_if_exists: false,
            name: b"GAMESCOPECTRL_REQUEST_SCREENSHOT",
        }))
        .map_err(|error| format!("capture_failed: resolving gamescope's screenshot atom: {error}"))?
        .atom();
    let path = Path::new(SCREENSHOT_PATH);
    let capture = {
        let mut newest = crate::poison::guard(&NEWEST_CAPTURE);
        *newest += 1;
        // A file left by an earlier screenshot must not pass for this one.
        let _ = std::fs::remove_file(path);
        *newest
    };
    connection.send_request(&ChangeProperty {
        mode: PropMode::Replace,
        window: root,
        property: request,
        r#type: ATOM_CARDINAL,
        data: &[BASE_PLANE_ONLY],
    });
    connection
        .flush()
        .map_err(|error| format!("capture_failed: asking gamescope for a screenshot: {error}"))?;
    // gamescope deletes the property once the file is written.
    let deadline = Instant::now() + SCREENSHOT_TIMEOUT;
    loop {
        let pending = connection
            .wait_for_reply(connection.send_request(&GetProperty {
                delete: false,
                window: root,
                property: request,
                r#type: ATOM_ANY,
                long_offset: 0,
                long_length: 1,
            }))
            .map_err(|error| format!("capture_failed: waiting for gamescope: {error}"))?
            .format()
            != 0;
        if !pending && path.exists() {
            break;
        }
        if Instant::now() >= deadline {
            std::thread::spawn(move || {
                discard_late(
                    path,
                    &NEWEST_CAPTURE,
                    capture,
                    LATE_SCREENSHOT_WAIT.as_millis() / LATE_SCREENSHOT_POLL.as_millis(),
                    || std::thread::sleep(LATE_SCREENSHOT_POLL),
                );
            });
            return Err("capture_failed: gamescope did not write the screenshot in time".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let decoded = image::ImageReader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| format!("capture_failed: reading gamescope's screenshot: {error}"))
        .and_then(|reader| {
            reader.decode().map_err(|error| {
                format!("capture_failed: decoding gamescope's screenshot: {error}")
            })
        });
    let _ = std::fs::remove_file(path);
    let image = decoded?.to_rgba8();
    // The game plane is already at the game's resolution, the space overlay
    // geometry is in; a different size is brought to it.
    let image = match super::warframe_window_size() {
        Some((game_width, game_height))
            if game_width >= 640
                && game_height >= 360
                && image.dimensions() != (game_width, game_height) =>
        {
            image::imageops::resize(
                &image,
                game_width,
                game_height,
                image::imageops::FilterType::Triangle,
            )
        }
        _ => image,
    };
    let (width, height) = image.dimensions();
    if width < 640 || height < 360 {
        return Err(format!(
            "capture_failed: Warframe capture is too small ({width}×{height})"
        ));
    }
    Ok(CapturedFrame {
        image,
        x: 0,
        y: 0,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screenshot(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("late-shot-{tag}-{}.png", std::process::id()))
    }

    #[test]
    fn a_screenshot_that_arrives_late_is_deleted() {
        let path = screenshot("late");
        let mut looks = 0;
        discard_late(&path, &Mutex::new(1), 1, 5, || {
            looks += 1;
            if looks == 2 {
                std::fs::write(&path, b"frame").unwrap();
            }
        });
        assert_eq!(looks, 2);
        assert!(!path.exists());
    }

    #[test]
    fn a_newer_capture_keeps_its_own_screenshot() {
        let path = screenshot("newer");
        let newest = Mutex::new(1);
        discard_late(&path, &newest, 1, 5, || {
            *newest.lock().unwrap() = 2;
            std::fs::write(&path, b"frame").unwrap();
        });
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
    }
}
