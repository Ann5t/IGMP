use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::{
    Win32::{
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::Com::*,
    },
    core::{Interface, Result},
};

// Read only the requested process's session meter. No samples are recorded.
fn peak(manager: &IAudioSessionManager2, pid: u32) -> Result<Option<f32>> {
    // SAFETY: the calling thread initialized COM and owns these interface references.
    unsafe {
        let sessions = manager.GetSessionEnumerator()?;
        let mut value: Option<f32> = None;
        for i in 0..sessions.GetCount()? {
            let session = sessions.GetSession(i)?;
            if let Ok(control) = session.cast::<IAudioSessionControl2>()
                && control.GetProcessId().ok() == Some(pid)
            {
                let meter: IAudioMeterInformation = session.cast()?;
                value = Some(meter.GetPeakValue()?.max(value.unwrap_or(0.)));
            }
        }
        Ok(value)
    }
}
fn observe(pid: u32, seconds: u64) -> Result<()> {
    let manager: IAudioSessionManager2 = unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let default = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        default.Activate(CLSCTX_ALL, None)?
    };
    println!("utc_ms,process,peak");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        let utc = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        if let Some(level) = peak(&manager, pid)? {
            println!("{utc},{pid},{level:.6}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let pid = args
        .next()
        .and_then(|x| x.parse().ok())
        .expect("process ID");
    let seconds = args.next().and_then(|x| x.parse().ok()).unwrap_or(25);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let result = observe(pid, seconds);
    unsafe {
        CoUninitialize();
    }
    result
}
