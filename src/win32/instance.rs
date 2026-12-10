pub(crate) fn instance_suffix() -> String {
    std::env::var("FILE_REXPLORER_INSTANCE")
        .ok()
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|s| format!("_{}", s))
        .unwrap_or_default()
}

pub fn extract_cli_open_path() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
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
