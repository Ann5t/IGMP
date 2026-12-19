//! Durable append-only sessions. Never called from the audio callback.
use serde_json::json;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

// Rust's aarch64-unknown-linux-ohos reports "linux" as the operating system.
const PLATFORM: &str = if cfg!(target_env = "ohos") {
    "harmonyos"
} else {
    std::env::consts::OS
};

pub struct Journal {
    file: File,
    id: String,
    install: String,
    base: Instant,
    seq: u64,
}
fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn installation(root: &Path) -> io::Result<String> {
    let path = root.join("installation.id");
    // Publish a complete ID atomically, even with multiple simultaneous lab sessions.
    if !path.exists() {
        let temp = root.join(format!(
            "{}.{}.{:x}.pending",
            stamp(),
            std::process::id(),
            fastrand::u64(..)
        ));
        let mut handle = File::create_new(&temp)?;
        let id = format!("{:x}-{:x}", stamp(), std::process::id());
        handle.write_all(id.as_bytes())?;
        handle.sync_data()?;
        drop(handle);
        let result = fs::hard_link(&temp, &path);
        if let Err(e) = result
            && e.kind() != io::ErrorKind::AlreadyExists
            && !path.exists()
        {
            fs::rename(&temp, &path)?;
        }
        let _ = fs::remove_file(temp);
    }
    let id = fs::read_to_string(path)?;
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid installation id",
        ));
    }
    Ok(id)
}
impl Journal {
    pub fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let install = installation(root)?;
        let stem = format!("{}-{}", stamp(), std::process::id());
        let mut n = 0;
        let (id, file) = loop {
            let id = format!("{stem}-{n}");
            match File::create_new(root.join(format!("{id}.jsonl"))) {
                Ok(f) => break (id, f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(e),
            }
        };
        let mut me = Self {
            file,
            id,
            install,
            base: Instant::now(),
            seq: 0,
        };
        me.write("start", 0)?;
        Ok(me)
    }
    pub fn ms(&self) -> u64 {
        self.base.elapsed().as_millis() as u64
    }
    pub fn write(&mut self, event: &'static str, value: i64) -> io::Result<()> {
        self.record(event, value.into())
    }
    /// Callers provide counters or approved identifiers only.
    pub fn record(&mut self, event: &'static str, value: serde_json::Value) -> io::Result<()> {
        self.seq += 1;
        let line = json!({
            "schema":1,"build":env!("CARGO_PKG_VERSION"),"platform":PLATFORM,
            "install":self.install,"session":self.id,"seq":self.seq,"utc_ms":stamp(),
            "elapsed_ms":self.ms(),"event":event,"value":value
        });
        let mut bytes = serde_json::to_vec(&line)?;
        bytes.push(b'\n');
        self.file.write_all(&bytes)?;
        if matches!(
            event,
            "start" | "drained" | "gap_deadline" | "exit" | "pause" | "output_failed"
        ) {
            self.file.sync_data()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_first_launch_uses_one_installation() {
        let root = std::env::temp_dir().join(format!("igmp-journal-{:x}", fastrand::u64(..)));
        let gate = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        gate.wait();
                        Journal::open(&root).unwrap()
                    })
                })
                .collect();
            let journals: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
            assert!(journals.iter().all(|j| j.install == journals[0].install));
            let first = fs::read(root.join(format!("{}.jsonl", journals[0].id))).unwrap();
            let event: serde_json::Value = serde_json::from_slice(&first).unwrap();
            assert_eq!(event["platform"], PLATFORM);
            assert_eq!(event["platform"] == "harmonyos", cfg!(target_env = "ohos"));
            assert_eq!(
                journals
                    .iter()
                    .map(|j| &j.id)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                8
            );
        });
        fs::remove_dir_all(root).unwrap();
    }
}
