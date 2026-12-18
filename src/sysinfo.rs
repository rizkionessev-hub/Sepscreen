//! Info perangkat keras untuk label renderer: nama CPU yang disesuaikan dengan PC masing-masing.

/// Rapikan nama CPU: "Intel(R) Core(TM) i5-6400 CPU @ 2.70GHz" -> "Intel Core i5-6400".
fn clean(raw: &str) -> String {
    let before_at = raw.split('@').next().unwrap_or(raw);
    let no_marks = before_at.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace("(r)", "");
    no_marks
        .split_whitespace()
        .filter(|t| {
            let l = t.to_ascii_lowercase();
            l != "cpu" && l != "processor" && !l.ends_with("-core") && !l.ends_with("ghz")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn raw_name() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "/v", "ProcessorNameString"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout).to_string();
    let line = txt.lines().find(|l| l.contains("ProcessorNameString"))?;
    Some(line.split("REG_SZ").nth(1)?.trim().to_string())
}

#[cfg(not(windows))]
fn raw_name() -> Option<String> {
    let txt = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    let line = txt.lines().find(|l| l.starts_with("model name"))?;
    Some(line.split(':').nth(1)?.trim().to_string())
}

pub fn cpu_name() -> String {
    raw_name().map(|n| clean(&n)).filter(|n| !n.is_empty()).unwrap_or_else(|| "CPU".to_string())
}
