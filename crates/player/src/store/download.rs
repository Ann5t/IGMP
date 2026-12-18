//! Resume only content-addressed resources. An interrupted prefix is
//! untrusted and lives separately from the verified cache and the user files.
use super::{Cancel, Error, Result, Store, copy_checked, stage};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::atomic::Ordering,
};

/// A lease is needed only on a cache miss that may start I/O. Reading a
/// ready asset or probing without permission to fetch never waits on one.
#[derive(Default)]
pub(super) struct Transfers {
    active: std::sync::Mutex<std::collections::BTreeSet<String>>,
    ready: std::sync::Condvar,
}
pub(super) struct Lease<'a>(&'a Transfers, &'a str);
impl Transfers {
    pub(super) fn acquire<'a>(&'a self, digest: &'a str, cancel: &Cancel) -> Result<Lease<'a>> {
        let mut active = self.active.lock().map_err(|_| Error::Cancelled)?;
        while active.contains(digest) {
            cancel.check()?;
            // A cancelled selection must be able to leave even while the owner
            // of this transfer is blocked in a socket read.
            active = self
                .ready
                .wait_timeout(active, std::time::Duration::from_millis(250))
                .map_err(|_| Error::Cancelled)?
                .0;
        }
        cancel.check()?;
        active.insert(digest.to_owned());
        Ok(Lease(self, digest))
    }
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.active.lock() {
            active.remove(self.1);
        }
        self.0.ready.notify_all();
    }
}

struct Wire<R> {
    inner: R,
    received: u64,
    interrupted: bool,
}
impl<R: Read> Read for Wire<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self
            .inner
            .read(buf)
            .inspect_err(|_| self.interrupted = true)?;
        self.received += n as u64;
        Ok(n)
    }
}

impl Store {
    pub(super) fn download(
        &self,
        path: &Path,
        url: &str,
        digest: &str,
        size: u64,
        cancel: &Cancel,
    ) -> Result<()> {
        if self.config().offline {
            return Err(Error::Missing);
        }
        cancel.check()?;
        let partial = path.with_extension("partial");
        let mut start = match partial.symlink_metadata() {
            Ok(m) if m.is_file() && m.len() < size => m.len(),
            Ok(_) => 0,
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e.into()),
        };
        // The full digest in the approved manifest identifies the exact bytes
        // expected, including when an origin ignores a Range request.
        // A slow but advancing transfer gets time proportional to the
        // approved size. The shorter per-read deadline still bounds stalls.
        let get = || {
            self.0
                .http
                .get(url)
                .config()
                .timeout_global(Some(std::time::Duration::from_secs(
                    25 + size / (128 * 1024),
                )))
                .build()
                .header("Accept-Encoding", "identity")
        };
        let mut request = get();
        if start > 0 {
            request = request.header("Range", format!("bytes={start}-"));
        }
        let mut response = match request.call() {
            Err(ureq::Error::StatusCode(416)) if start > 0 => {
                cancel.check()?;
                start = 0;
                get().call()
            }
            result => result,
        }
        .map_err(|e| match e {
            ureq::Error::StatusCode(404 | 410) => Error::Missing,
            _ => Error::Network,
        })?;
        cancel.check()?;
        match response.status().as_u16() {
            200 => start = 0,
            206 if start > 0 => {
                let expected = format!("bytes {start}-{}/{size}", size - 1);
                if response
                    .headers()
                    .get("content-range")
                    .is_none_or(|h| h != expected.as_str())
                {
                    // Do not repeat a range that this server cannot describe correctly.
                    let _ = fs::remove_file(&partial);
                    return Err(Error::Integrity);
                }
            }
            _ => return Err(Error::Network),
        }
        let mut wire = Wire {
            inner: response.body_mut().as_reader(),
            received: 0,
            interrupted: false,
        };
        let mut incomplete = false;
        let result = stage(path, |out| {
            // Stream both parts through one digest. Never decode the prefix.
            let prefix = if start > 0 {
                Some(fs::File::open(&partial)?.take(start))
            } else {
                None
            };
            let copied = match prefix {
                Some(prefix) => copy_checked(prefix.chain(&mut wire), out, digest, size, cancel),
                None => copy_checked(&mut wire, out, digest, size, cancel),
            };
            cancel.check()?;
            match copied {
                Ok(true) => Ok(path),
                Err(e) if !wire.interrupted => Err(e),
                _ if start + wire.received < size => {
                    if wire.received == 0 {
                        return Err(Error::Network);
                    }
                    incomplete = true;
                    Ok(&partial)
                }
                _ if wire.interrupted => Err(Error::Network),
                _ => Err(Error::Integrity),
            }
        });
        self.0
            .downloaded
            .fetch_add(wire.received, Ordering::Relaxed);
        if matches!(result, Err(Error::Integrity)) {
            let _ = fs::remove_file(&partial);
        }
        result?;
        if incomplete {
            return Err(Error::Network);
        }
        if start > 0 || partial.exists() {
            let _ = fs::remove_file(partial);
        }
        self.remember_verified(path, digest, size);
        Ok(())
    }
}
