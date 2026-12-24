//! "Stay active": on by default, switched off from the profile menu.

use std::sync::OnceLock;
use tokio::sync::watch;

static SWITCH: OnceLock<watch::Sender<bool>> = OnceLock::new();

/// The file whose presence means "switched off". Only the app has a folder.
fn off_file() -> Option<std::path::PathBuf> {
    Some(crate::mcp::dir()?.join("stay-active-off"))
}

pub(crate) fn switch() -> &'static watch::Sender<bool> {
    SWITCH.get_or_init(|| watch::channel(off_file().is_some_and(|f| !f.exists())).0)
}

pub fn enabled() -> bool {
    *switch().borrow()
}

/// Remembered for the next starts of the app.
pub fn set_enabled(on: bool) -> std::io::Result<()> {
    let Some(file) = off_file() else { return Ok(()) };
    if on {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    } else {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, "")?;
    }
    switch().send_replace(on);
    Ok(())
}
