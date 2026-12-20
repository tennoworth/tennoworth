//! One clipboard handle lives for the whole process: on X11 the owner of a
//! selection must stay alive to serve it, so a handle dropped after copying
//! would take the copied text with it.

use std::sync::Mutex;

/// Trade chat takes far less; the cap only keeps the page from filling the
/// clipboard through IPC.
const MAX_COPY_BYTES: usize = 4096;

static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

pub(crate) fn copy(text: &str) -> Result<(), String> {
    let mut guard = CLIPBOARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // A handle whose display connection broke fails every call; reopen once.
    for attempt in 0..2 {
        if guard.is_none() {
            *guard =
                Some(arboard::Clipboard::new().map_err(|e| format!("opening the clipboard: {e}"))?);
        }
        let Some(clipboard) = guard.as_mut() else {
            continue;
        };
        match clipboard.set_text(text) {
            Ok(()) => return Ok(()),
            Err(error) if attempt == 0 => {
                tracing::warn!("clipboard write failed, reopening: {error}");
                *guard = None;
            }
            Err(error) => return Err(format!("writing the clipboard: {error}")),
        }
    }
    Err("writing the clipboard failed".into())
}

/// Put an RGBA picture on the clipboard, through the same long-lived handle:
/// on X11 the picture is served from this process until something else is
/// copied.
pub(crate) fn copy_image(width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
    let mut guard = CLIPBOARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let image = arboard::ImageData {
        width: width as usize,
        height: height as usize,
        bytes: rgba.into(),
    };
    for attempt in 0..2 {
        if guard.is_none() {
            *guard =
                Some(arboard::Clipboard::new().map_err(|e| format!("opening the clipboard: {e}"))?);
        }
        let Some(clipboard) = guard.as_mut() else {
            continue;
        };
        match clipboard.set_image(image.clone()) {
            Ok(()) => return Ok(()),
            Err(error) if attempt == 0 => {
                tracing::warn!("clipboard image write failed, reopening: {error}");
                *guard = None;
            }
            Err(error) => return Err(format!("writing the clipboard: {error}")),
        }
    }
    Err("writing the clipboard failed".into())
}

/// Copy text the page chose. WebKit's own clipboard API needs a real click or
/// key press, and a controller's A reaches the page as neither.
#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    copyable(&text)?;
    copy(&text).map_err(|_| "Could not copy.".to_string())
}

fn copyable(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Nothing to copy.".into());
    }
    if text.len() > MAX_COPY_BYTES {
        return Err("That text is too long to copy.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_non_empty_text_within_the_cap() {
        assert!(copyable("Pyrana Prime Set").is_ok());
        assert!(copyable(&"a".repeat(MAX_COPY_BYTES)).is_ok());
        assert!(copyable(" ").is_err());
        assert!(copyable(&"a".repeat(MAX_COPY_BYTES + 1)).is_err());
    }
}
