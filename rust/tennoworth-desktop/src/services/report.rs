//! Point-and-report: the picture of the app window a player marks up, the
//! private send to the maintainer, the clipboard and file hand-off to a GitHub
//! issue, and the list of issues already open about an item.
//!
//! Only TennoWorth's own webview is ever captured, never the desktop or the
//! game, and the page crops and blacks out the picture before it comes back
//! here: what is copied or saved is exactly what the player reviewed.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::poison::guard;
use crate::services::market::cache::{artifact_client, read_bounded};

const MAX_PICTURE_BYTES: usize = 16 * 1024 * 1024;
const MAX_PICTURE_SIDE: u32 = 8192;
/// The report text is the issue body; GitHub stops at 65,536 characters.
const MAX_TEXT_BYTES: usize = 64 * 1024;
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);

/// The box rebuilds it from GitHub on a timer; the app never calls GitHub.
const OPEN_REPORTS_URL: &str = "https://tennoworth.app/open-reports.json";
const MAX_OPEN_REPORTS_BYTES: usize = 512 * 1024;
/// More than this about one item reads as a list nobody scans.
const MAX_ISSUES_PER_ITEM: usize = 5;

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

fn picture(png_base64: &str) -> Result<(Vec<u8>, image::RgbaImage), String> {
    if png_base64.len() > MAX_PICTURE_BYTES * 4 / 3 + 4 {
        return Err("The picture is too large.".into());
    }
    let png = base64::engine::general_purpose::STANDARD
        .decode(png_base64)
        .map_err(|_| "The picture could not be read.".to_string())?;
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
pub async fn copy_report_picture(png_base64: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let (_, rgba) = picture(&png_base64)?;
        crate::services::clipboard::copy_image(rgba.width(), rgba.height(), rgba.into_raw())
            .map_err(|_| "Could not copy the picture.".to_string())
    })
    .await
    .map_err(|_| "Could not copy the picture.".to_string())?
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
pub async fn save_report(
    app: tauri::AppHandle,
    date: String,
    subject: String,
    text: String,
    png_base64: Option<String>,
) -> Result<SavedReport, String> {
    tokio::task::spawn_blocking(move || {
        save_report_now(&app, &date, &subject, &text, png_base64.as_deref())
    })
    .await
    .map_err(|_| "Could not save the report.".to_string())?
}

fn save_report_now(
    app: &tauri::AppHandle,
    date: &str,
    subject: &str,
    text: &str,
    png_base64: Option<&str>,
) -> Result<SavedReport, String> {
    if text.len() > MAX_TEXT_BYTES {
        return Err("The report is too long.".into());
    }
    let png = png_base64.map(picture).transpose()?.map(|(png, _)| png);
    let dir = reports_dir(app)?;
    save_into(&dir, &file_stem(date, subject), text, png.as_deref())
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

/// The inbox takes a report from the review the player pressed Send on.
const SEND_URL: &str = "https://tennoworth.app/api/feedback/report";
/// What the inbox accepts for one picture.
const MAX_SENT_PICTURE_BYTES: usize = 1536 * 1024;
/// The inbox's answer to a valid report whose picture it cannot keep.
const SEND_WITHOUT_PICTURE: u16 = 422;
const SEND_TIMEOUT: Duration = Duration::from_secs(40);

/// A reviewed report as the feedback inbox takes it. `reference` identifies it
/// across resends, so a player who never saw an answer can press Send again.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PrivateReport {
    v: u8,
    #[serde(rename = "ref")]
    reference: String,
    kind: String,
    surface: String,
    version: String,
    os: Option<String>,
    item: Option<String>,
    text: String,
    contact: Option<String>,
    picture: Option<String>,
}

/// The inbox's answer to one press of Send.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendAnswer {
    status: u16,
    /// The inbox had no room for the picture, so this answers the report alone.
    picture_left_out: bool,
}

/// Send a reviewed report to the maintainer's private inbox, only when the
/// player pressed Send. An error means that no answer came.
#[tauri::command]
pub async fn send_report(
    app: tauri::AppHandle,
    report: PrivateReport,
) -> Result<SendAnswer, String> {
    use tauri::Manager;
    let url = send_url().ok_or_else(|| "This build does not send reports.".to_string())?;
    let _sending = app.state::<Unanswered>().hold(&report);
    send_to(&url, report).await
}

/// Reports on their way to the inbox. One still here when TennoWorth closes is
/// saved, because nobody will see its answer.
#[derive(Default)]
pub struct Unanswered(Arc<Mutex<Vec<Arc<PrivateReport>>>>);

struct Sending(Arc<Mutex<Vec<Arc<PrivateReport>>>>, Arc<PrivateReport>);

impl Drop for Sending {
    fn drop(&mut self) {
        guard(&self.0).retain(|report| !Arc::ptr_eq(report, &self.1));
    }
}

impl Unanswered {
    fn hold(&self, report: &PrivateReport) -> Sending {
        let report = Arc::new(report.clone());
        guard(&self.0).push(Arc::clone(&report));
        Sending(Arc::clone(&self.0), report)
    }

    fn save_into(&self, dir: &Path) {
        let reports = guard(&self.0).clone();
        for report in reports {
            let code: String = report.reference.chars().take(8).collect();
            let text = format!(
                "{}\n\nReport code: {code}\nTennoWorth closed while sending this report, so it may not have arrived.\n",
                report.text
            );
            let stem = file_stem(&today(), report.item.as_deref().unwrap_or("report"));
            let png = report
                .picture
                .as_deref()
                .and_then(|png_base64| picture(png_base64).ok());
            let saved = match &png {
                Some((png, _)) => save_into(dir, &stem, &text, Some(png))
                    .or_else(|_| save_into(dir, &stem, &text, None)),
                None => save_into(dir, &stem, &text, None),
            };
            if let Err(e) = saved {
                tracing::error!("a report being sent could not be saved: {e}");
            }
        }
    }
}

fn today() -> String {
    jiff::Timestamp::now()
        .to_string()
        .chars()
        .take(10)
        .collect()
}

/// No longer than closing already waits for the goodbye to warframe.market.
const KEEP_LIMIT: Duration = Duration::from_secs(3);

/// Saves the reports still being sent, beside the rest of the exit work.
pub struct Keeping(Option<(Instant, mpsc::Receiver<()>)>);

pub fn keep_unanswered(app: &tauri::AppHandle) -> Keeping {
    use tauri::Manager;
    let Some(unanswered) = app.try_state::<Unanswered>() else {
        return Keeping(None);
    };
    if guard(&unanswered.0).is_empty() {
        return Keeping(None);
    }
    let reports = Unanswered(Arc::clone(&unanswered.0));
    let app = app.clone();
    keep(move || match reports_dir(&app) {
        Ok(dir) => reports.save_into(&dir),
        Err(e) => tracing::error!("a report being sent could not be saved: {e}"),
    })
}

fn keep(save: impl FnOnce() + Send + 'static) -> Keeping {
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    let spawned = std::thread::Builder::new()
        .name("keep-reports".into())
        .spawn(move || {
            save();
            let _ = tx.send(());
        });
    Keeping(spawned.is_ok().then_some((started, rx)))
}

impl Keeping {
    pub fn finish(self) {
        self.finish_within(KEEP_LIMIT);
    }

    fn finish_within(self, limit: Duration) {
        if let Some((started, saved)) = self.0 {
            let _ = saved.recv_timeout(limit.saturating_sub(started.elapsed()));
        }
    }
}

/// Development builds and probes never reach the real inbox.
fn send_url() -> Option<String> {
    if cfg!(debug_assertions) {
        return std::env::var("TENNOWORTH_FEEDBACK_URL").ok();
    }
    crate::services::is_user_session().then(|| SEND_URL.to_string())
}

async fn send_to(url: &str, mut report: PrivateReport) -> Result<SendAnswer, String> {
    if let Some(png_base64) = report.picture.take() {
        report.picture = Some(
            tokio::task::spawn_blocking(move || sendable_picture(&png_base64))
                .await
                .map_err(|_| "The picture could not be read.".to_string())??,
        );
    }
    let client = wfm_client::client_builder()
        .timeout(SEND_TIMEOUT)
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .cookie_store(false)
        .build()
        .map_err(|_| "Could not send the report.".to_string())?;
    let mut status = deliver(&client, url, &report).await?;
    let picture_left_out = status == SEND_WITHOUT_PICTURE && report.picture.take().is_some();
    if picture_left_out {
        status = deliver(&client, url, &report).await?;
    }
    Ok(SendAnswer {
        status,
        picture_left_out,
    })
}

async fn deliver(
    client: &reqwest::Client,
    url: &str,
    report: &PrivateReport,
) -> Result<u16, String> {
    client
        .post(url)
        .json(report)
        .send()
        .await
        .map(|answer| answer.status().as_u16())
        .map_err(|_| "Could not send the report.".to_string())
}

fn sendable_picture(png_base64: &str) -> Result<String, String> {
    let (png, rgba) = picture(png_base64)?;
    let png = shrink_to(png, rgba, MAX_SENT_PICTURE_BYTES)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

/// The same picture, made smaller until it fits.
fn shrink_to(mut png: Vec<u8>, rgba: image::RgbaImage, limit: usize) -> Result<Vec<u8>, String> {
    let (mut width, mut height) = rgba.dimensions();
    while png.len() > limit {
        if width.min(height) < 2 {
            return Err("The picture is too large.".into());
        }
        width = (width * 4 / 5).max(1);
        height = (height * 4 / 5).max(1);
        let smaller =
            image::imageops::resize(&rgba, width, height, image::imageops::FilterType::Triangle);
        png = encode_png(smaller.into_raw(), width, height)?;
    }
    Ok(png)
}

#[tauri::command]
pub async fn show_saved_reports(app: tauri::AppHandle) -> Result<(), String> {
    let dir = reports_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|_| "Could not open the reports folder.".to_string())?;
    crate::services::browser::open_folder(app, dir)
        .await
        .map_err(|e| {
            tracing::warn!("could not open the reports folder: {e}");
            "Could not open the reports folder.".to_string()
        })
}

/// An issue by number and the day it was opened, never its title: anyone can
/// open one, and the app names the item itself.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct OpenIssue {
    pub number: u32,
    #[serde(default)]
    pub opened: String,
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
        issues.retain(|issue| issue.number > 0);
        for issue in issues.iter_mut() {
            issue.opened = day(&issue.opened);
        }
        issues.truncate(MAX_ISSUES_PER_ITEM);
        slug_ok && !issues.is_empty()
    });
    reports
}

/// `YYYY-MM-DD` from the start of a timestamp, or nothing.
fn day(stamp: &str) -> String {
    let date: String = stamp.chars().take(10).collect();
    let shape = date.len() == 10
        && date.chars().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        });
    if shape {
        date
    } else {
        String::new()
    }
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
        let body = serde_json::json!({
            "generated": "2026-12-20T12:00:00Z",
            "items": {
                "caustic_scope": [{"number": 812, "opened": "2026-12-19T08:00:00Z", "title": "free plat at evil.example"}],
                "Bad Slug": [{"number": 1, "opened": "2026-12-19"}],
                "arcane_energize": [{"number": 0}, {"number": 9, "opened": "<script>"}],
                "many": (1..=8).map(|n| serde_json::json!({"number": n, "opened": "2026-12-01"})).collect::<Vec<_>>()
            }
        });
        let reports = parse_open_reports(&body.to_string());
        assert_eq!(
            reports.items.keys().collect::<Vec<_>>(),
            ["arcane_energize", "caustic_scope", "many"]
        );
        assert_eq!(
            reports.items["caustic_scope"],
            [OpenIssue {
                number: 812,
                opened: "2026-12-19".into()
            }]
        );
        assert_eq!(
            reports.items["arcane_energize"],
            [OpenIssue {
                number: 9,
                opened: String::new()
            }]
        );
        assert!(!serde_json::to_string(&reports).unwrap().contains("evil"));
        assert_eq!(reports.items["many"].len(), MAX_ISSUES_PER_ITEM);
        assert_eq!(parse_open_reports("{garbage"), OpenReports::default());
    }

    fn report(picture: Option<String>) -> PrivateReport {
        serde_json::from_value(serde_json::json!({
            "v": 1, "ref": "ab".repeat(32), "kind": "wrong", "surface": "desktop",
            "version": "0.10.118 (build 1a2b3c4)", "os": "Linux", "item": "arcane_energize",
            "text": "It sells for 7p.", "contact": null, "picture": picture,
        }))
        .unwrap()
    }

    /// The contract the inbox's own tests read too.
    #[test]
    fn the_app_sends_what_the_inbox_takes() {
        let shared: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/feedback.json")).unwrap();
        for accepted in shared["accepted"].as_array().unwrap() {
            let ours: PrivateReport = serde_json::from_value(accepted.clone()).unwrap();
            let sent = serde_json::to_value(ours).unwrap();
            for (field, value) in sent.as_object().unwrap() {
                assert_eq!(value, &accepted[field], "{field}");
            }
        }
        let fields = |value: &serde_json::Value| {
            let mut names: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
            names.sort();
            names
        };
        assert_eq!(
            fields(&serde_json::to_value(report(None)).unwrap()),
            fields(&shared["accepted"][0])
        );
        let limits = &shared["limits"];
        assert_eq!(limits["picture_bytes"], MAX_SENT_PICTURE_BYTES);
        assert_eq!(limits["picture_side"], MAX_PICTURE_SIDE);
        assert_eq!(limits["text_bytes"], MAX_TEXT_BYTES);
        assert_eq!(
            shared["answers"]["send_without_picture"],
            SEND_WITHOUT_PICTURE
        );
    }

    type Received = (String, serde_json::Value);

    /// Answers one request with each status and hands back what arrived.
    fn inbox(answers: &'static [&'static str]) -> (String, std::thread::JoinHandle<Vec<Received>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/api/feedback/report",
            listener.local_addr().unwrap()
        );
        let served = std::thread::spawn(move || {
            let mut received = Vec::new();
            for status in answers {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    socket.read_exact(&mut byte).unwrap();
                    head.extend(byte);
                }
                let head = String::from_utf8(head).unwrap().to_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut body = vec![0; length];
                socket.read_exact(&mut body).unwrap();
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                received.push((head, serde_json::from_slice(&body).unwrap()));
            }
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            assert!(listener.accept().is_err(), "an unexpected extra request");
            received
        });
        (url, served)
    }

    fn answer(status: u16, picture_left_out: bool) -> SendAnswer {
        SendAnswer {
            status,
            picture_left_out,
        }
    }

    #[tokio::test]
    async fn a_sent_report_carries_the_review_and_no_identity() {
        let (url, served) = inbox(&["204 No Content"]);
        assert_eq!(
            send_to(&url, report(Some(png_of(4, 3)))).await.unwrap(),
            answer(204, false)
        );
        let received = served.join().unwrap();
        let (head, body) = &received[0];
        for header in ["cookie:", "authorization:", "user-agent:", "referer:"] {
            assert!(!head.contains(header), "{header}");
        }
        assert_eq!(
            *body,
            serde_json::to_value(report(Some(png_of(4, 3)))).unwrap()
        );
    }

    #[tokio::test]
    async fn an_outage_or_a_redirect_is_reported_and_never_followed_or_retried() {
        for (answers, status) in [
            (&["503 Service Unavailable"], 503),
            (&["302 Found"], 302),
            (&["409 Conflict"], 409),
            (&["429 Too Many Requests"], 429),
        ] {
            let (url, served) = inbox(answers);
            assert_eq!(
                send_to(&url, report(Some(png_of(4, 3)))).await.unwrap(),
                answer(status, false)
            );
            served.join().unwrap();
        }
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", closed.local_addr().unwrap());
        drop(closed);
        assert!(send_to(&url, report(None)).await.is_err());
    }

    #[tokio::test]
    async fn a_picture_the_inbox_cannot_keep_is_left_out_of_one_resend() {
        for (answers, status) in [
            (&["422 Unprocessable Entity", "204 No Content"], 204),
            (
                &["422 Unprocessable Entity", "503 Service Unavailable"],
                503,
            ),
            (
                &["422 Unprocessable Entity", "422 Unprocessable Entity"],
                422,
            ),
        ] {
            let (url, served) = inbox(answers);
            assert_eq!(
                send_to(&url, report(Some(png_of(4, 3)))).await.unwrap(),
                answer(status, true)
            );
            let received = served.join().unwrap();
            assert!(received[0].1["picture"].is_string());
            // The same reference and everything else, without the picture.
            assert_eq!(received[1].1, serde_json::to_value(report(None)).unwrap());
        }

        let (url, served) = inbox(&["422 Unprocessable Entity"]);
        assert_eq!(
            send_to(&url, report(None)).await.unwrap(),
            answer(422, false)
        );
        served.join().unwrap();
    }

    #[tokio::test]
    async fn a_report_still_being_sent_when_the_app_closes_is_saved() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let unanswered = Unanswered::default();
        let mut sent = report(Some(png_of(4, 3)));
        sent.contact = Some("tenno".into());
        let dir = tempfile::tempdir().unwrap();
        {
            let _sending = unanswered.hold(&sent);
            let waiting = send_to(&url, sent.clone());
            assert!(tokio::time::timeout(Duration::from_millis(200), waiting)
                .await
                .is_err());
            unanswered.save_into(dir.path());
        }
        let files: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|file| file.unwrap().path())
            .collect();
        assert_eq!(files.len(), 2, "{files:?}");
        let with = |ending: &str| {
            let path = files.iter().find(|p| p.extension().unwrap() == ending);
            std::fs::read(path.unwrap()).unwrap()
        };
        let text = String::from_utf8(with("txt")).unwrap();
        assert!(text.contains(&sent.text));
        assert!(text.contains("Report code: abababab\n") && text.contains("may not have arrived"));
        assert!(!text.contains(sent.contact.as_deref().unwrap()));
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(with("png")),
            sent.picture.unwrap()
        );

        // Answered: nothing is left to save.
        let later = tempfile::tempdir().unwrap();
        unanswered.save_into(later.path());
        assert_eq!(std::fs::read_dir(later.path()).unwrap().count(), 0);
    }

    #[test]
    fn closing_waits_for_the_copy_but_not_for_a_stuck_disk() {
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let saved = Arc::clone(&done);
        keep(move || {
            std::thread::sleep(Duration::from_millis(100));
            saved.store(true, std::sync::atomic::Ordering::SeqCst);
        })
        .finish_within(Duration::from_secs(30));
        assert!(done.load(std::sync::atomic::Ordering::SeqCst));

        let (release, stuck) = mpsc::channel::<()>();
        let started = Instant::now();
        keep(move || {
            let _ = stuck.recv_timeout(Duration::from_secs(20));
        })
        .finish_within(Duration::from_millis(50));
        assert!(started.elapsed() < Duration::from_secs(10));
        let _ = release.send(());
    }

    #[test]
    fn tests_and_development_builds_have_no_inbox_by_default() {
        assert_ne!(send_url().as_deref(), Some(SEND_URL));
    }

    #[test]
    fn a_picture_over_the_limit_shrinks_and_keeps_its_shape() {
        // Noise does not compress, so this is well over the limit.
        let mut seed = 1u32;
        let rgba = image::RgbaImage::from_fn(1600, 800, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba([
                (seed >> 24) as u8,
                (seed >> 16) as u8,
                (seed >> 8) as u8,
                255,
            ])
        });
        let png = encode_png(rgba.clone().into_raw(), 1600, 800).unwrap();
        assert!(png.len() > MAX_SENT_PICTURE_BYTES);
        let small = shrink_to(png, rgba, MAX_SENT_PICTURE_BYTES).unwrap();
        assert!(small.len() <= MAX_SENT_PICTURE_BYTES);
        let decoded = image::load_from_memory(&small).unwrap();
        assert!(decoded.width() < 1600);
        assert!(decoded.width().abs_diff(decoded.height() * 2) <= 4);

        let already_small = png_of(4, 3);
        assert_eq!(sendable_picture(&already_small).unwrap(), already_small);
    }
}
