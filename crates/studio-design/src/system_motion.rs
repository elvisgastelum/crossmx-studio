//! Reduced-motion fallback for Linux desktops: asks GNOME when gpui reports no
//! reduced motion.

/// Reads `enable-animations` output: `Some(true)`, `Some(false)` or `None`.
pub fn parse_enable_animations(s: &str) -> Option<bool> {
    match s.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// gpui reads the XDG portal `reduced-motion` key. The portal may be missing
/// (Ubuntu 24.04's 1.18.4 lacks the key) or may report false. Whenever
/// `cx.reduce_motion()` is still false after `gpui_kit::init`, ask GNOME
/// instead. The app calls this once at start-up, after `gpui_kit::init`; it
/// runs `gsettings` once and blocks briefly. Does nothing outside Linux.
#[cfg(target_os = "linux")]
pub fn apply_system_reduced_motion(cx: &mut gpui::App) {
    if cx.reduce_motion() {
        return;
    }
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output();
    if let Ok(output) = output
        && parse_enable_animations(&String::from_utf8_lossy(&output.stdout)) == Some(false)
    {
        cx.set_reduce_motion(true);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn apply_system_reduced_motion(_cx: &mut gpui::App) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gsettings_output() {
        assert_eq!(parse_enable_animations("true\n"), Some(true));
        assert_eq!(parse_enable_animations(" false \n"), Some(false));
        assert_eq!(parse_enable_animations(""), None);
        assert_eq!(parse_enable_animations("'maybe'"), None);
    }
}
