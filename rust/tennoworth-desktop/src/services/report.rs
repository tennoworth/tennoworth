//! Point-and-report: the picture of the app window a player marks up, the
//! clipboard and file hand-off to a GitHub issue, and the list of issues
//! already open about an item.
//!
//! Only TennoWorth's own webview is ever captured, never the desktop or the
//! game, and the page crops and blacks out the picture before it comes back
//! here: what is copied or saved is exactly what the player reviewed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::services::market::cache::{artifact_client, read_bounded};

/// A marked-up picture is a crop of one window; this only stops the page from
/// pushing arbitrary data through IPC.
const MAX_PICTURE_BYTES: usize = 16 * 1024 * 1024;
/// A window's own edge is the largest crop a report can hold.
const MAX_PICTURE_SIDE: u32 = 8192;
/// The report text is the issue body; GitHub stops at 65,536 characters.
const MAX_TEXT_BYTES: usize = 64 * 1024;
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);

/// Same origin as the market snapshot, so the audited egress list is unchanged.
/// The box rebuilds it from GitHub on a timer; the app never calls GitHub.
const OPEN_REPORTS_URL: &str = "https://tennoworth.app/open-reports.json";
const MAX_OPEN_REPORTS_BYTES: usize = 512 * 1024;
/// More than this about one item reads as a list nobody scans.
const MAX_ISSUES_PER_ITEM: usize = 5;
const MAX_TITLE_CHARS: usize = 200;

/// The window as it looks right now, as PNG bytes.
#[tauri::command]
pub async fn capture_report_picture(
    webview: tauri::Webview,
) -> Result<tauri::ipc::Response, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    webview
        .with_webview(move |platform| capture(&platform, tx))
        .map_err(|e| format!("reaching the window: {e}"))?;
    let png = tokio::time::timeout(CAPTURE_TIMEOUT, rx)
        .await
        .map_err(|_| "taking the picture timed out".to_string())?
        .map_err(|_| "the picture was never taken".to_string())??;
    Ok(tauri::ipc::Response::new(png))
}

type Delivery = tokio::sync::oneshot::Sender<Result<Vec<u8>, String>>;

#[cfg(target_os = "linux")]
fn capture(platform: &tauri::webview::PlatformWebview, tx: Delivery) {
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
    platform.inner().snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::NONE,
        None::<&gtk::gio::Cancellable>,
        move |result| {
            let png = result
                .map_err(|e| format!("taking the picture: {e}"))
                .and_then(surface_png);
            let _ = tx.send(png);
        },
    );
}

#[cfg(target_os = "linux")]
fn surface_png(surface: cairo::Surface) -> Result<Vec<u8>, String> {
    let mut image = cairo::ImageSurface::try_from(surface)
        .map_err(|_| "the picture is not an image".to_string())?;
    let (width, height, stride) = (image.width(), image.height(), image.stride());
    if image.format() != cairo::Format::ARgb32 && image.format() != cairo::Format::Rgb24 {
        return Err(format!("unexpected picture format {:?}", image.format()));
    }
    let opaque = image.format() == cairo::Format::Rgb24;
    let data = image
        .data()
        .map_err(|e| format!("reading the picture: {e}"))?;
    let rgba = argb32_to_rgba(
        &data,
        width as usize,
        height as usize,
        stride as usize,
        opaque,
    );
    encode_png(rgba, width as u32, height as u32)
}

/// Cairo keeps pixels as native-endian, premultiplied 32-bit ARGB; PNG wants
/// straight RGBA bytes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn argb32_to_rgba(
    data: &[u8],
    width: usize,
    height: usize,
    stride: usize,
    opaque: bool,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 4);
    for row in data.chunks(stride).take(height) {
        for px in row.as_chunks::<4>().0.iter().take(width) {
            let argb = u32::from_ne_bytes(*px);
            let a = if opaque { 255 } else { (argb >> 24) as u8 };
            let straight = |c: u32| -> u8 {
                let c = (c & 0xff) as u16;
                match a {
                    0 => 0,
                    255 => c as u8,
                    a => ((c * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8,
                }
            };
            out.extend_from_slice(&[straight(argb >> 16), straight(argb >> 8), straight(argb), a]);
        }
    }
    out
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn encode_png(rgba: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let image = image::RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "the picture has the wrong size".to_string())?;
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| format!("encoding the picture: {e}"))?;
    Ok(png.into_inner())
}

#[cfg(target_os = "windows")]
fn capture(platform: &tauri::webview::PlatformWebview, tx: Delivery) {
    use std::sync::{Arc, Mutex};
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::Win32::UI::Shell::SHCreateMemStream;

    // The handler and the failure path below both may answer; whichever runs
    // first takes the sender.
    let tx = Arc::new(Mutex::new(Some(tx)));
    let answer = {
        let tx = Arc::clone(&tx);
        move |result: Result<Vec<u8>, String>| {
            if let Some(tx) = tx.lock().ok().and_then(|mut slot| slot.take()) {
                let _ = tx.send(result);
            }
        }
    };
    // SAFETY: Tauri runs this on the webview's own thread with a live
    // controller. The stream outlives the call: the handler owns a clone and
    // WebView2 keeps its own reference until it has written the picture.
    let started = unsafe {
        let Some(stream) = SHCreateMemStream(None) else {
            return answer(Err("no memory for the picture".into()));
        };
        let written = stream.clone();
        let done = answer.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            done(
                result
                    .map_err(|e| format!("taking the picture: {e}"))
                    .and_then(|()| read_stream(&written)),
            );
            Ok(())
        }));
        platform.controller().CoreWebView2().and_then(|webview| {
            webview.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        })
    };
    if let Err(e) = started {
        answer(Err(format!("taking the picture: {e}")));
    }
}

#[cfg(target_os = "windows")]
fn read_stream(stream: &windows::Win32::System::Com::IStream) -> Result<Vec<u8>, String> {
    use windows::Win32::System::Com::STREAM_SEEK_SET;
    let mut png = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    // SAFETY: the stream is a live memory stream; `chunk` is valid for its
    // length and `read` for the call.
    unsafe {
        stream
            .Seek(0, STREAM_SEEK_SET, None)
            .map_err(|e| format!("reading the picture: {e}"))?;
        loop {
            let mut read = 0u32;
            stream
                .Read(
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    Some(&mut read),
                )
                .ok()
                .map_err(|e| format!("reading the picture: {e}"))?;
            if read == 0 {
                break;
            }
            let read = chunk
                .get(..read as usize)
                .ok_or_else(|| "reading the picture: bad length".to_string())?;
            png.extend_from_slice(read);
            if png.len() > MAX_PICTURE_BYTES {
                return Err("the picture is too large".into());
            }
        }
    }
    Ok(png)
}

/// A PNG the page made, checked before it reaches the clipboard or a file.
fn picture(png_base64: &str) -> Result<(Vec<u8>, image::RgbaImage), String> {
    if png_base64.len() > MAX_PICTURE_BYTES * 4 / 3 + 4 {
        return Err("The picture is too large.".into());
    }
    let png = base64::engine::general_purpose::STANDARD
        .decode(png_base64)
        .map_err(|_| "The picture could not be read.".to_string())?;
    // The limits refuse a PNG that claims a huge size before anything is
    // allocated for it: a few compressed kilobytes can declare gigabytes.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PICTURE_SIDE);
    limits.max_image_height = Some(MAX_PICTURE_SIDE);
    limits.max_alloc = Some(u64::from(MAX_PICTURE_SIDE) * u64::from(MAX_PICTURE_SIDE) * 4);
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => "The picture is too large.".to_string(),
        _ => "The picture could not be read.".to_string(),
    })?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return Err("The picture could not be read.".into());
    }
    Ok((png, decoded.to_rgba8()))
}

/// Put the reviewed picture on the clipboard, for the player to paste into the
/// GitHub issue: an issue link cannot carry a file.
#[tauri::command]
pub fn copy_report_picture(png_base64: String) -> Result<(), String> {
    let (_, rgba) = picture(&png_base64)?;
    crate::services::clipboard::copy_image(rgba.width(), rgba.height(), rgba.into_raw())
        .map_err(|_| "Could not copy the picture.".to_string())
}

/// Where a saved report goes: the documents folder when the system has one,
/// so a player can find it to post on Discord.
fn reports_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|_| "No folder to save the report in.".to_string())?;
    Ok(base.join("TennoWorth").join("reports"))
}

/// A file name from the item and the date, with nothing a file system or a
/// shell could read as a path.
fn file_stem(date: &str, subject: &str) -> String {
    let mut slug = String::new();
    for c in subject.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    let date: String = date
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '-')
        .take(10)
        .collect();
    if slug.is_empty() {
        format!("{date}-report")
    } else {
        format!("{date}-{slug}")
    }
}

/// A free name in `dir`: a second report about the same item the same day
/// must not overwrite the first.
fn free_stem(dir: &Path, stem: &str) -> String {
    let taken =
        |s: &str| dir.join(format!("{s}.txt")).exists() || dir.join(format!("{s}.png")).exists();
    if !taken(stem) {
        return stem.to_string();
    }
    (2..1000)
        .map(|n| format!("{stem}-{n}"))
        .find(|s| !taken(s))
        .unwrap_or_else(|| format!("{stem}-{}", std::process::id()))
}

#[derive(Serialize)]
pub struct SavedReport {
    folder: String,
    picture: Option<String>,
    text: String,
}

/// Save the report as a picture and a text file, for a player without a
/// GitHub account, and as the copy a lost clipboard falls back to.
#[tauri::command]
pub fn save_report(
    app: tauri::AppHandle,
    date: String,
    subject: String,
    text: String,
    png_base64: Option<String>,
) -> Result<SavedReport, String> {
    if text.len() > MAX_TEXT_BYTES {
        return Err("The report is too long.".into());
    }
    let png = png_base64
        .as_deref()
        .map(picture)
        .transpose()?
        .map(|(png, _)| png);
    let dir = reports_dir(&app)?;
    save_into(&dir, &file_stem(&date, &subject), &text, png.as_deref())
}

fn save_into(
    dir: &Path,
    stem: &str,
    text: &str,
    png: Option<&[u8]>,
) -> Result<SavedReport, String> {
    std::fs::create_dir_all(dir).map_err(|_| "Could not make the reports folder.".to_string())?;
    let stem = free_stem(dir, stem);
    let text_path = dir.join(format!("{stem}.txt"));
    let picture_path = png.map(|_| dir.join(format!("{stem}.png")));
    if let (Some(path), Some(png)) = (&picture_path, png) {
        std::fs::write(path, png).map_err(|_| "Could not save the picture.".to_string())?;
    }
    std::fs::write(&text_path, text).map_err(|_| "Could not save the report.".to_string())?;
    Ok(SavedReport {
        folder: dir.display().to_string(),
        picture: picture_path.map(|p| p.display().to_string()),
        text: text_path.display().to_string(),
    })
}

/// Open the reports folder in the system file manager. Only that folder: the
/// page never names a path to open.
#[tauri::command]
pub fn show_saved_reports(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = reports_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|_| "Could not open the reports folder.".to_string())?;
    app.opener()
        .open_path(dir.display().to_string(), None::<&str>)
        .map_err(|_| "Could not open the reports folder.".to_string())
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct OpenIssue {
    pub number: u32,
    pub title: String,
}

#[derive(Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct OpenReports {
    #[serde(default)]
    pub generated: String,
    /// Open "price looks wrong" issues, by item slug.
    #[serde(default)]
    pub items: std::collections::BTreeMap<String, Vec<OpenIssue>>,
}

/// The issues already open about each item. An empty list when the file cannot
/// be read: "already reported?" is a convenience, never a gate on posting.
#[tauri::command]
pub async fn open_reports() -> OpenReports {
    tokio::task::spawn_blocking(fetch_open_reports)
        .await
        .unwrap_or_default()
}

fn fetch_open_reports() -> OpenReports {
    let url =
        std::env::var("TENNOWORTH_OPEN_REPORTS_URL").unwrap_or_else(|_| OPEN_REPORTS_URL.into());
    let body = artifact_client()
        .and_then(|client| client.get(&url).send().ok())
        .filter(|resp| resp.status().is_success())
        .and_then(|resp| read_bounded(resp, MAX_OPEN_REPORTS_BYTES).ok());
    body.map(|body| parse_open_reports(&body))
        .unwrap_or_default()
}

/// Keeps only well-formed entries: the file is ours, but a bad push must not
/// put a 10,000-character title in the drawer.
fn parse_open_reports(body: &str) -> OpenReports {
    let Ok(mut reports) = serde_json::from_str::<OpenReports>(body) else {
        return OpenReports::default();
    };
    reports.items.retain(|slug, issues| {
        let slug_ok = !slug.is_empty()
            && slug.len() <= 128
            && slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        issues.retain(|issue| issue.number > 0 && !issue.title.trim().is_empty());
        for issue in issues.iter_mut() {
            if issue.title.chars().count() > MAX_TITLE_CHARS {
                issue.title = issue.title.chars().take(MAX_TITLE_CHARS).collect();
            }
        }
        issues.truncate(MAX_ISSUES_PER_ITEM);
        slug_ok && !issues.is_empty()
    });
    reports
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(width: u32, height: u32) -> String {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        base64::engine::general_purpose::STANDARD.encode(png.into_inner())
    }

    /// PNG's chunk checksum, so the test can rewrite a header and keep it valid.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn cairo_pixels_become_straight_rgba() {
        // One opaque orange pixel and one half-transparent white one, as
        // premultiplied native-endian ARGB with a padded stride.
        let orange = 0xff_ff_80_00u32.to_ne_bytes();
        let half_white = 0x80_80_80_80u32.to_ne_bytes();
        let mut data = Vec::new();
        data.extend_from_slice(&orange);
        data.extend_from_slice(&half_white);
        data.extend_from_slice(&[0; 8]);
        let rgba = argb32_to_rgba(&data, 2, 1, 16, false);
        assert_eq!(rgba, vec![0xff, 0x80, 0x00, 0xff, 0xff, 0xff, 0xff, 0x80]);
        // Rgb24 has no alpha: its top byte is padding.
        let rgb24 = 0x00_11_22_33u32.to_ne_bytes();
        assert_eq!(
            argb32_to_rgba(&rgb24, 1, 1, 4, true),
            vec![0x11, 0x22, 0x33, 0xff]
        );
    }

    #[test]
    fn only_a_reasonable_png_is_copied_or_saved() {
        assert!(picture(&png_of(3, 2)).is_ok());
        assert!(picture("not base64!").is_err());
        let jpeg_magic =
            base64::engine::general_purpose::STANDARD.encode([0xff, 0xd8, 0xff, 0xe0, 0, 0]);
        assert!(picture(&jpeg_magic).is_err());
        assert_eq!(
            picture(&png_of(MAX_PICTURE_SIDE + 1, 1)).unwrap_err(),
            "The picture is too large."
        );
        // A tiny PNG whose header claims 60,000 x 60,000 pixels is refused by
        // its header, not after allocating 14 GB for it.
        let mut bomb = base64::engine::general_purpose::STANDARD
            .decode(png_of(1, 1))
            .unwrap();
        bomb[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        bomb[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        let crc = crc32(&bomb[12..29]);
        bomb[29..33].copy_from_slice(&crc.to_be_bytes());
        let bomb = base64::engine::general_purpose::STANDARD.encode(bomb);
        assert_eq!(picture(&bomb).unwrap_err(), "The picture is too large.");
    }

    #[test]
    fn a_file_name_is_the_date_and_the_item_and_nothing_else() {
        assert_eq!(
            file_stem("2026-12-20", "Arcane Energize"),
            "2026-12-20-arcane-energize"
        );
        assert_eq!(
            file_stem("2026-12-20", "../../etc/passwd"),
            "2026-12-20-etc-passwd"
        );
        assert_eq!(file_stem("2026-12-20/..", "Ω"), "2026-12-20-report");
        assert_eq!(
            file_stem("2026-12-20", "C:\\Windows\\x"),
            "2026-12-20-c-windows-x"
        );
    }

    #[test]
    fn a_second_report_the_same_day_does_not_overwrite_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let first = save_into(dir.path(), "2026-12-20-caustic-scope", "one", Some(b"png")).unwrap();
        let second = save_into(dir.path(), "2026-12-20-caustic-scope", "two", None).unwrap();
        assert!(first.text.ends_with("2026-12-20-caustic-scope.txt"));
        assert!(second.text.ends_with("2026-12-20-caustic-scope-2.txt"));
        assert_eq!(second.picture, None);
        assert_eq!(std::fs::read_to_string(&first.text).unwrap(), "one");
        assert_eq!(std::fs::read(first.picture.unwrap()).unwrap(), b"png");
    }

    #[test]
    fn open_reports_keep_only_well_formed_entries() {
        let long = "x".repeat(500);
        let body = serde_json::json!({
            "generated": "2026-12-20T12:00:00Z",
            "items": {
                "caustic_scope": [{"number": 812, "title": "Price looks wrong: Caustic Scope"}],
                "Bad Slug": [{"number": 1, "title": "t"}],
                "arcane_energize": [{"number": 0, "title": "no number"}, {"number": 9, "title": long}],
                "empty": [{"number": 3, "title": "  "}],
                "many": (1..=8).map(|n| serde_json::json!({"number": n, "title": "t"})).collect::<Vec<_>>()
            }
        });
        let reports = parse_open_reports(&body.to_string());
        assert_eq!(
            reports.items.keys().collect::<Vec<_>>(),
            ["arcane_energize", "caustic_scope", "many"]
        );
        assert_eq!(
            reports.items["arcane_energize"][0].title.chars().count(),
            MAX_TITLE_CHARS
        );
        assert_eq!(reports.items["many"].len(), MAX_ISSUES_PER_ITEM);
        assert_eq!(parse_open_reports("{garbage"), OpenReports::default());
    }
}
