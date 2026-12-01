//! Whether the system is in Do Not Disturb or a Focus. The system already holds back
//! Hashtype's notifications then, but it knows nothing about the chime Hashtype plays
//! itself, so the chime asks here first.
//!
//! Windows and Linux can be asked, as a best effort: when the check cannot tell, the
//! answer is "not quiet" and the chime plays as before. macOS cannot be asked at all, so
//! there the system plays the chime itself.

/// Where the system cannot be asked, it can still be given the chime to play with the
/// notification, and it then leaves the sound out along with the notification.
pub const SYSTEM_PLAYS_CHIME: bool = cfg!(target_os = "macos");
/// The system sound used for that.
pub const SYSTEM_CHIME: &str = "Glass";

/// True while Do Not Disturb or a Focus looks to be on.
pub fn active() -> bool {
    system()
}

/// macOS does not let an app ask. The Focus file needs Full Disk Access, the menu bar
/// setting older versions had is gone, and Apple's own Focus status needs a signed app
/// and a permission of its own. So on macOS the chime is handed to the system instead
/// (see `SYSTEM_PLAYS_CHIME`), and this is never asked.
#[cfg(target_os = "macos")]
fn system() -> bool {
    false
}

/// Windows says when it is holding notifications back: a full-screen app or game, a
/// presentation, or quiet hours. It has no documented way to read the Do Not Disturb
/// switch itself, so that alone is not noticed.
#[cfg(target_os = "windows")]
fn system() -> bool {
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_ACCEPTS_NOTIFICATIONS, QUNS_NOT_PRESENT};
    let mut state = QUNS_ACCEPTS_NOTIFICATIONS;
    let asked = unsafe { SHQueryUserNotificationState(&mut state) };
    // Not present means the screen is locked or a screen saver is up, which is not a
    // request for quiet.
    asked == 0 && state != QUNS_ACCEPTS_NOTIFICATIONS && state != QUNS_NOT_PRESENT
}

/// GNOME's Do Not Disturb switch turns notification banners off. KDE and others that
/// follow the notification standard say whether notifications are inhibited.
#[cfg(target_os = "linux")]
fn system() -> bool {
    let gnome = output("gsettings", &["get", "org.gnome.desktop.notifications", "show-banners"])
        .is_some_and(|text| text.trim() == "false");
    gnome
        || output(
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.freedesktop.Notifications",
                "Inhibited",
            ],
        )
        .is_some_and(|text| inhibited(&text))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn system() -> bool {
    false
}

/// What a small system tool printed, if it ran and succeeded.
#[cfg(target_os = "linux")]
fn output(tool: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(tool).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether the answer to the "Inhibited" question, such as `(<true>,)`, is yes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn inhibited(answer: &str) -> bool {
    answer.contains("<true>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_inhibited_answer() {
        assert!(inhibited("(<true>,)\n"));
        assert!(!inhibited("(<false>,)\n"));
        assert!(!inhibited(""));
    }

    #[test]
    fn asking_never_fails() {
        // Whatever this machine has or lacks, the question gets an answer.
        let _ = active();
    }
}
