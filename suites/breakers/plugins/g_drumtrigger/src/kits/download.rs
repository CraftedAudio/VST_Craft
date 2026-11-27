//! Downloads a kit's archive from its publisher. A broken or cancelled download is kept as
//! `<file>.part` and resumed from where it stopped.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// Some hosts refuse requests without a browser-like agent.
const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) G-DrumTrigger kit installer";

/// Downloads `url` to `dest`, unless a complete copy is already there (`size` bytes, when
/// known). `tick(done, total)` reports progress; `cancelled` is checked between chunks.
pub fn fetch(url: &str, dest: &Path, size: u64, cancelled: &dyn Fn() -> bool, tick: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    if let Ok(m) = std::fs::metadata(dest) {
        if size == 0 || m.len() == size {
            tick(m.len(), m.len());
            return Ok(());
        }
        let _ = std::fs::remove_file(dest);
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let part = dest.with_extension(format!("{}.part", dest.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default()));
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20)).timeout_read(Duration::from_secs(60)).user_agent(AGENT).build();
    let mut attempts = 0;
    loop {
        attempts += 1;
        match fetch_once(&agent, url, &part, size, cancelled, tick) {
            Ok(()) => break,
            Err(e) if e == super::CANCELLED => return Err(e),
            // A dropped connection: try again from where it stopped
            Err(e) if attempts < 4 && e.starts_with("network:") => std::thread::sleep(Duration::from_secs(2)),
            Err(e) => return Err(e.trim_start_matches("network:").trim().to_owned()),
        }
    }
    std::fs::rename(&part, dest).map_err(|e| format!("{}: {e}", dest.display()))
}

fn fetch_once(agent: &ureq::Agent, url: &str, part: &Path, size: u64, cancelled: &dyn Fn() -> bool, tick: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if size > 0 && have == size {
        return Ok(());
    }
    let mut req = agent.get(url);
    if have > 0 {
        req = req.set("Range", &format!("bytes={have}-"));
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(416, _)) if have > 0 => {
            // Nothing left to fetch, or the part is bad: start over
            let _ = std::fs::remove_file(part);
            return Err("network: range not satisfiable".into());
        }
        Err(ureq::Error::Status(code, _)) => return Err(format!("The server answered {code} for {url}")),
        Err(e) => return Err(format!("network: {e}")),
    };
    if resp.content_type().starts_with("text/html") {
        return Err("The download site sent a web page instead of the file (it may be busy or over its daily limit). Try again later.".into());
    }
    let resumed = resp.status() == 206;
    let mut done = if resumed { have } else { 0 };
    let total = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).map(|n| n + done).unwrap_or(size);
    let mut file = OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(part).map_err(|e| format!("{}: {e}", part.display()))?;
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 1 << 18];
    tick(done, total);
    loop {
        if cancelled() {
            return Err(super::CANCELLED.into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("network: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", part.display()))?;
        done += n as u64;
        tick(done, total);
    }
    file.flush().map_err(|e| e.to_string())?;
    if total > 0 && done < total {
        return Err(format!("network: the download stopped at {done} of {total} bytes"));
    }
    Ok(())
}
