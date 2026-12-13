pub(crate) fn instance_suffix() -> String {
    std::env::var("FILE_REXPLORER_INSTANCE")
        .ok()
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|s| format!("_{}", s))
        .or_else(|| super::update::test_mode().then(|| "_testupdate".to_string()))
        .unwrap_or_default()
}

pub fn extract_cli_open_path() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--wait-pid" {
            i += 2;
            continue;
        }
        if args[i] == "--open" {
            if let Some(p) = args.get(i + 1) {
                let trimmed = p.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
            i += 2;
            continue;
        }
        if !args[i].starts_with("--") {
            let trimmed = args[i].trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        i += 1;
    }
    None
}

/// Startup trace (`FILE_REXPLORER_TRACE=<file>`): appends `<ms since process creation> <label>`.
/// Costs nothing when the variable is not set.
pub fn trace(label: &str) {
    use std::sync::OnceLock;
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    let Some(path) = PATH.get_or_init(|| std::env::var("FILE_REXPLORER_TRACE").ok().filter(|p| !p.is_empty())) else { return };
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let now = unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user);
        GetSystemTimePreciseAsFileTime()
    };
    let ms = (ft(now).saturating_sub(ft(created))) as f64 / 10_000.0;
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{ms:8.1} {label}");
    }
}
