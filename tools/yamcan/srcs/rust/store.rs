use core::ffi::{c_char, c_int};
use std::error::Error;
use std::ffi::CString;

use crate::CanFrame;

unsafe extern "C" {
    fn CANRX_storeFrame(rx: *const CanFrame);
    fn YAMCAN_shared_init_static();
    fn YAMCAN_shared_init_shm(name: *const c_char) -> c_int;
}

pub fn init_static() {
    unsafe { YAMCAN_shared_init_static() };
}

pub fn init_shmem(name: &str) -> Result<(), Box<dyn Error>> {
    let c_name = CString::new(name)?;
    let rc = unsafe { YAMCAN_shared_init_shm(c_name.as_ptr()) };
    if rc != 0 {
        return Err(format!("YAMCAN_shared_init_shm failed for '{name}'").into());
    }
    Ok(())
}

/// Submit this frame to the configured embedded RX store and its stream validation.
///
/// # Safety
/// The caller must serialize access to the selected store as required by YamcanConfig.
pub unsafe fn store(frame: &CanFrame) {
    unsafe {
        CANRX_storeFrame(frame);
    }
}
