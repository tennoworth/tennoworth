//! Launch host applications without the AppImage's private runtime libraries.

use std::path::PathBuf;

use tauri_plugin_opener::OpenerExt;

#[expect(clippy::disallowed_methods, reason = "outside the AppImage")]
pub async fn open(app: tauri::AppHandle, url: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if let Some(appdir) = linux::appdir() {
        return linux::open(url.into(), appdir).await;
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Show a folder in the player's file manager.
#[expect(clippy::disallowed_methods, reason = "outside the AppImage")]
pub async fn open_folder(app: tauri::AppHandle, folder: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if let Some(appdir) = linux::appdir() {
        return linux::open(folder.into(), appdir).await;
    }
    app.opener()
        .open_path(folder.display().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::{OsStr, OsString};
    use std::io;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    const LAUNCH_LIMIT: Duration = Duration::from_millis(1500);

    pub(super) fn appdir() -> Option<OsString> {
        std::env::var_os("APPDIR").filter(|dir| !dir.is_empty())
    }

    fn host_paths(value: &OsStr, appdir: &Path) -> io::Result<OsString> {
        std::env::join_paths(std::env::split_paths(value).filter(|path| {
            !path.starts_with(appdir)
                // An in-app update can leave paths from previous mounts in the environment.
                && !path.components().any(|part| part.as_os_str().as_encoded_bytes().starts_with(b".mount_"))
        }))
        .map_err(io::Error::other)
    }

    fn prepare(
        command: &mut Command,
        appdir: &Path,
        env: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> io::Result<()> {
        for (key, value) in env {
            if matches!(
                key.to_str(),
                Some(
                    "PATH"
                        | "LD_LIBRARY_PATH"
                        | "LD_PRELOAD"
                        | "XDG_DATA_DIRS"
                        | "GTK_PATH"
                        | "QT_PLUGIN_PATH"
                        | "QML2_IMPORT_PATH"
                        | "GIO_MODULE_DIR"
                        | "GIO_EXTRA_MODULES"
                        | "GTK_DATA_PREFIX"
                        | "GTK_EXE_PREFIX"
                        | "GTK_IM_MODULE_FILE"
                        | "GSETTINGS_SCHEMA_DIR"
                        | "GDK_PIXBUF_MODULE_FILE"
                        | "GDK_PIXBUF_MODULEDIR"
                )
            ) {
                let cleaned = host_paths(&value, appdir)?;
                if cleaned.is_empty() {
                    command.env_remove(key);
                } else {
                    command.env(key, cleaned);
                }
            }
        }
        Ok(())
    }

    pub(super) async fn open(target: OsString, appdir: OsString) -> Result<(), String> {
        tauri::async_runtime::spawn_blocking(move || {
            let mut command = Command::new("xdg-open");
            command
                .arg(target)
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            prepare(&mut command, Path::new(&appdir), std::env::vars_os())?;
            launch(&mut command, LAUNCH_LIMIT)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e: io::Error| e.to_string())
    }

    fn launch(command: &mut Command, limit: Duration) -> io::Result<()> {
        let mut child = command.spawn()?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("launcher".into())
            .spawn(move || {
                let _ = tx.send(child.wait());
            })?;
        match rx.recv_timeout(limit) {
            Ok(status) => {
                let status = status?;
                if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other(format!("launcher failed: {status}")))
                }
            }
            Err(_) => Ok(()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reports_launcher_failure_instead_of_only_successful_spawn() {
            let limit = Duration::from_secs(30);
            assert!(launch(Command::new("/bin/sh").args(["-c", "exit 0"]), limit).is_ok());
            assert!(launch(Command::new("/bin/sh").args(["-c", "exit 4"]), limit).is_err());
            assert!(launch(&mut Command::new("/nonexistent/xdg-open"), limit).is_err());
        }

        #[test]
        fn a_launcher_that_is_the_browser_is_not_waited_for_and_leaves_no_process() {
            let dir = tempfile::tempdir().unwrap();
            let mut browser = Command::new("/bin/sh");
            browser.current_dir(dir.path()).args([
                "-c",
                "echo $$ > pid; n=0; while [ ! -e closed ] && [ $n -lt 300 ]; do sleep 0.1; n=$((n+1)); done; touch ended",
            ]);
            launch(&mut browser, Duration::from_millis(500)).unwrap();
            assert!(
                !dir.path().join("ended").exists(),
                "waited for the browser to close"
            );
            let pid = std::fs::read_to_string(dir.path().join("pid")).unwrap();
            let process = Path::new("/proc").join(pid.trim());
            assert!(process.exists());
            std::fs::write(dir.path().join("closed"), "").unwrap();
            for _ in 0..200 {
                if !process.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("the closed browser is still a child process");
        }

        #[test]
        fn strips_current_and_previous_appimage_paths_but_preserves_host_paths() {
            let mut command = Command::new("xdg-open");
            prepare(&mut command, Path::new("/opt/TennoWorth.AppDir"), [
                ("PATH".into(), "/opt/TennoWorth.AppDir/usr/bin:/tmp/.mount_TennoWold/usr/bin:/usr/local/bin:/usr/bin".into()),
                ("LD_LIBRARY_PATH".into(), "/opt/TennoWorth.AppDir/usr/lib:/tmp/.mount_TennoWold/usr/lib:/opt/host/lib".into()),
                ("GIO_EXTRA_MODULES".into(), "/opt/TennoWorth.AppDir/usr/lib/gio/modules".into()),
                ("XDG_DATA_DIRS".into(), "/opt/TennoWorth.AppDir/usr/share:/usr/share".into()),
                ("DBUS_SESSION_BUS_ADDRESS".into(), "unix:path=/run/user/1000/bus".into()),
            ]).unwrap();
            let env: std::collections::HashMap<_, _> = command.get_envs().collect();
            assert_eq!(
                env.get(OsStr::new("PATH")),
                Some(&Some(OsStr::new("/usr/local/bin:/usr/bin")))
            );
            assert_eq!(
                env.get(OsStr::new("LD_LIBRARY_PATH")),
                Some(&Some(OsStr::new("/opt/host/lib")))
            );
            assert_eq!(env.get(OsStr::new("GIO_EXTRA_MODULES")), Some(&None));
            assert_eq!(
                env.get(OsStr::new("XDG_DATA_DIRS")),
                Some(&Some(OsStr::new("/usr/share")))
            );
            assert!(!env.contains_key(OsStr::new("DBUS_SESSION_BUS_ADDRESS")));
        }
    }
}
