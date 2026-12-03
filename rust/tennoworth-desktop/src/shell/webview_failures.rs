//! Records when a webview's own process fails. Nothing is reloaded: that can
//! loop, or lose a listing review.

use crate::services::diagnostics::{self, Problem, ProblemCode};
use tauri::plugin::{Builder, TauriPlugin};

/// A plugin because Tauri calls this hook for every webview it creates, the
/// sign-in, overlay and notice windows included.
pub(crate) fn plugin() -> TauriPlugin<tauri::Wry> {
    Builder::new("webview-failures")
        .on_webview_ready(|webview| {
            let _ = webview.with_webview(|platform| watch(&platform));
        })
        .build()
}

fn report(code: Option<ProblemCode>) {
    if let Some(code) = code {
        diagnostics::record(Problem::new(code));
    }
}

#[cfg(target_os = "linux")]
fn watch(platform: &tauri::webview::PlatformWebview) {
    use webkit2gtk::WebViewExt;
    platform
        .inner()
        .connect_web_process_terminated(|_, reason| report(code(reason)));
}

#[cfg(target_os = "linux")]
fn code(reason: webkit2gtk::WebProcessTerminationReason) -> Option<ProblemCode> {
    use webkit2gtk::WebProcessTerminationReason as Reason;
    match reason {
        Reason::Crashed => Some(ProblemCode::PageCrashed),
        Reason::ExceededMemoryLimit => Some(ProblemCode::PageMemoryLimit),
        // The app asked for it.
        Reason::TerminatedByApi => None,
        _ => Some(ProblemCode::PageFailed),
    }
}

#[cfg(target_os = "windows")]
fn watch(platform: &tauri::webview::PlatformWebview) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND;
    use webview2_com::ProcessFailedEventHandler;
    let handler = ProcessFailedEventHandler::create(Box::new(|_, args| {
        if let Some(args) = args {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: WebView2 lends valid arguments for the length of the
            // callback, and `kind` outlives the call.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            report(code(kind));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: Tauri runs this on the webview's own thread with a live
    // controller. WebView2 keeps its own reference to the handler.
    let _ = unsafe {
        platform
            .controller()
            .CoreWebView2()
            .and_then(|webview| webview.add_ProcessFailed(&handler, &mut token))
    };
}

#[cfg(target_os = "windows")]
fn code(
    kind: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND,
) -> Option<ProblemCode> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED as BROWSER,
        COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED as GPU,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED as RENDERER,
    };
    match kind {
        RENDERER => Some(ProblemCode::RendererExited),
        BROWSER => Some(ProblemCode::BrowserExited),
        GPU => Some(ProblemCode::GpuExited),
        // The page is still there after the rest. Some recover on their own,
        // and an unresponsive page is reported again and again.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn each_reason_has_a_code_unless_the_app_asked_for_it() {
        use webkit2gtk::WebProcessTerminationReason as Reason;
        assert_eq!(code(Reason::Crashed), Some(ProblemCode::PageCrashed));
        assert_eq!(
            code(Reason::ExceededMemoryLimit),
            Some(ProblemCode::PageMemoryLimit)
        );
        assert_eq!(code(Reason::__Unknown(9)), Some(ProblemCode::PageFailed));
        assert_eq!(code(Reason::TerminatedByApi), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn only_a_lost_renderer_browser_or_gpu_process_has_a_code() {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND as Kind;
        // Browser, renderer, unresponsive, frame, utility, sandbox, GPU.
        let codes = (0..=6).map(|kind| code(Kind(kind))).collect::<Vec<_>>();
        assert_eq!(
            codes,
            [
                Some(ProblemCode::BrowserExited),
                Some(ProblemCode::RendererExited),
                None,
                None,
                None,
                None,
                Some(ProblemCode::GpuExited)
            ]
        );
    }
}
