//! HID report operations on owned device handles.

use std::io;

use std::ffi::c_void;

use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidP_GetCaps, HIDP_CAPS, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Foundation::HANDLE;

use super::{Handle, OverlappedFile};

// The HidD calls return a Win32 BOOLEAN, one byte. windows-sys 0.61 declares
// it as a Rust `bool`, and a `bool` that holds any byte but 0 or 1 is
// undefined behaviour; Windows documents TRUE and FALSE here, but nothing
// makes hid.dll return exactly 1. So they are declared here with the byte
// they return, which is compared with 0. The link attribute is the one
// windows-sys uses for hid.dll.
#[link(name = "hid.dll", kind = "raw-dylib", modifiers = "+verbatim")]
extern "system" {
    fn HidD_SetFeature(device: HANDLE, report: *const c_void, len: u32) -> u8;
    fn HidD_GetFeature(device: HANDLE, report: *mut c_void, len: u32) -> u8;
    fn HidD_SetOutputReport(device: HANDLE, report: *const c_void, len: u32) -> u8;
    fn HidD_GetInputReport(device: HANDLE, report: *mut c_void, len: u32) -> u8;
    fn HidD_FlushQueue(device: HANDLE) -> u8;
    fn HidD_GetPreparsedData(device: HANDLE, data: *mut PHIDP_PREPARSED_DATA) -> u8;
    fn HidD_FreePreparsedData(data: PHIDP_PREPARSED_DATA) -> u8;
}

fn len(n: usize) -> io::Result<u32> {
    u32::try_from(n).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "report too long"))
}

impl Handle {
    pub fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        // SAFETY: The live handle and immutable slice remain valid for this call.
        if unsafe { HidD_SetFeature(self.raw(), buf.as_ptr().cast(), len(buf.len())?) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        // SAFETY: The live handle and writable slice remain valid for this call.
        if unsafe { HidD_GetFeature(self.raw(), buf.as_mut_ptr().cast(), len(buf.len())?) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn set_output_report(&mut self, buf: &[u8]) -> io::Result<()> {
        // SAFETY: The live handle and immutable slice remain valid for this call.
        if unsafe { HidD_SetOutputReport(self.raw(), buf.as_ptr().cast(), len(buf.len())?) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn get_input_report(&mut self, buf: &mut [u8]) -> io::Result<()> {
        // SAFETY: The live handle and writable slice remain valid for this call.
        if unsafe { HidD_GetInputReport(self.raw(), buf.as_mut_ptr().cast(), len(buf.len())?) } != 0
        {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn flush_hid(&mut self) -> io::Result<()> {
        // SAFETY: The device handle is live for this call.
        if unsafe { HidD_FlushQueue(self.raw()) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn hid_caps(&self) -> Option<HIDP_CAPS> {
        let mut pp = 0;
        // SAFETY: The output pointer is valid; the handle is live.
        if unsafe { HidD_GetPreparsedData(self.raw(), &mut pp) } == 0 {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        // SAFETY: The preparsed data came from HidD and remains live here.
        let status = unsafe { HidP_GetCaps(pp, &mut caps) };
        // SAFETY: This call releases exactly the preparsed data acquired above.
        unsafe { HidD_FreePreparsedData(pp) };
        (status >= 0).then_some(caps)
    }
}

impl OverlappedFile {
    // These exclusive borrows also exclude an overlapped read/write on the
    // same file. Every such operation has been reaped before these can run.
    pub fn set_feature(&mut self, buf: &[u8]) -> io::Result<()> {
        self.handle.set_feature(buf)
    }

    pub fn get_feature(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.handle.get_feature(buf)
    }

    pub fn set_output_report(&mut self, buf: &[u8]) -> io::Result<()> {
        self.handle.set_output_report(buf)
    }

    pub fn get_input_report(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.handle.get_input_report(buf)
    }

    pub fn flush_hid(&mut self) -> io::Result<()> {
        self.handle.flush_hid()
    }

    pub fn hid_caps(&self) -> Option<HIDP_CAPS> {
        self.handle.hid_caps()
    }
}
