//! Reduced-motion fallback for Linux desktops whose portal lacks the setting.

/// Reads `enable-animations` output: `Some(true)`, `Some(false)` or `None`.
pub fn parse_enable_animations(s: &str) -> Option<bool> {
    match s.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// gpui reads the XDG portal `reduced-motion` key, which the Ubuntu 24.04
/// portal (1.18.4) lacks. When gpui did not find it, ask GNOME instead.
/// Does nothing outside Linux.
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
