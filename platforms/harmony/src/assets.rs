//! Native resource manager initialized on the UI thread. Each worker opens
//! an independent handle to the requested entry inside the HAP.
use std::{
    ffi::{CString, c_void},
    io::{self, Read},
    ptr::NonNull,
};

unsafe extern "C" {
    fn igmp_raw_open(name: *const std::ffi::c_char) -> *mut c_void;
    fn OH_ResourceManager_ReadRawFile(file: *mut c_void, buf: *mut u8, size: usize) -> i32;
    fn igmp_raw_close(file: *mut c_void);
}

#[derive(Debug)]
pub struct Library;
struct Asset(NonNull<c_void>);

impl igmp_player::store::Bundle for Library {
    fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        if !name
            .split('/')
            .all(|s| !s.is_empty() && s != ".." && s != "." && !s.contains('\\'))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = CString::new(format!("library/{name}"))?;
        // SAFETY: path lives through open and the manager outlives the controller.
        let file =
            NonNull::new(unsafe { igmp_raw_open(path.as_ptr()) }).ok_or(io::ErrorKind::NotFound)?;
        Ok(Box::new(Asset(file)))
    }
}
impl Read for Asset {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        // SAFETY: exclusive access to both the file cursor and output buffer.
        let n = unsafe {
            OH_ResourceManager_ReadRawFile(
                self.0.as_ptr(),
                bytes.as_mut_ptr(),
                bytes.len().min(i32::MAX as usize),
            )
        };
        usize::try_from(n).map_err(|_| io::Error::other("rawfile read"))
    }
}
impl Drop for Asset {
    fn drop(&mut self) {
        // SAFETY: this Asset is the sole owner.
        unsafe { igmp_raw_close(self.0.as_ptr()) };
    }
}
