//! Kernel streaming property ioctl with stable aligned METHOD_NEITHER buffers.

use std::io;

use windows_sys::Win32::Media::KernelStreaming::IOCTL_KS_PROPERTY;
use windows_sys::Win32::System::IO::{
    CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
};

use super::OverlappedFile;

const ERROR_MORE_DATA: i32 = 234;
const ERROR_IO_PENDING: i32 = 997;
const WAIT_TIMEOUT: i32 = 258;

/// A buffer aligned for the driver, which reads it in place (`METHOD_NEITHER`).
fn aligned(bytes: &[u8]) -> Vec<u64> {
    let mut v = vec![0u64; bytes.len().div_ceil(8).max(1)];
    // SAFETY: The u64 allocation is aligned and contains at least bytes.len()
    // writable bytes. The view lasts only for this copy.
    let dst = unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr().cast::<u8>(), bytes.len()) };
    dst.copy_from_slice(bytes);
    v
}

impl OverlappedFile {
    pub fn ks_property(
        &mut self,
        request: &[u8],
        data: &mut [u8],
        timeout_ms: u32,
    ) -> io::Result<usize> {
        let input_len = u32::try_from(request.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let output_len = u32::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let input = aligned(request);
        let mut output = aligned(data);
        let mut ov = OVERLAPPED {
            hEvent: self.event.0.raw(),
            ..Default::default()
        };
        let mut n = 0u32;
        // SAFETY: Input and output buffers are aligned, sized as stated, and
        // remain live until the request completes or cancellation is reaped.
        let ok = unsafe {
            DeviceIoControl(
                self.handle.raw(),
                IOCTL_KS_PROPERTY,
                input.as_ptr().cast(),
                input_len,
                output.as_mut_ptr().cast(),
                output_len,
                &mut n,
                &mut ov,
            )
        };
        let mut result = if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        };
        if matches!(&result, Err(e) if e.raw_os_error() == Some(ERROR_IO_PENDING)) {
            // SAFETY: The event is private and the exclusive borrow excludes
            // any second request on this handle, so only this request signals
            // completion. OVERLAPPED and both buffers stay live for this wait.
            result =
                if unsafe { GetOverlappedResultEx(self.handle.raw(), &ov, &mut n, timeout_ms, 0) }
                    != 0
                {
                    Ok(())
                } else {
                    let e = io::Error::last_os_error();
                    if e.raw_os_error() == Some(WAIT_TIMEOUT) {
                        // The buffers must outlive the request: cancel it
                        // and wait until it is gone.
                        // SAFETY: The pending request and all its storage are live.
                        unsafe { CancelIoEx(self.handle.raw(), &ov) };
                        // SAFETY: The private event can only be signaled by
                        // this request. This wait reaps its cancellation before
                        // the aligned buffers and OVERLAPPED leave scope.
                        unsafe { GetOverlappedResult(self.handle.raw(), &ov, &mut n, 1) };
                        Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the camera did not answer",
                        ))
                    } else {
                        // A failed wait need not mean the request has completed.
                        // Keep both METHOD_NEITHER buffers live until it has.
                        // SAFETY: The request and its storage remain live here.
                        unsafe { CancelIoEx(self.handle.raw(), &ov) };
                        let mut ignored = 0u32;
                        // SAFETY: Only this request can signal its private
                        // event, so the wait reaps it before storage is freed.
                        unsafe { GetOverlappedResult(self.handle.raw(), &ov, &mut ignored, 1) };
                        Err(e)
                    }
                };
        }
        match result {
            // A partial answer: the caller checks its length.
            Err(e) if e.raw_os_error() != Some(ERROR_MORE_DATA) => Err(e),
            _ => {
                let n = (n as usize).min(data.len());
                // SAFETY: `n` is within the allocated output byte extent.
                let src = unsafe { std::slice::from_raw_parts(output.as_ptr().cast::<u8>(), n) };
                data[..n].copy_from_slice(src);
                Ok(n)
            }
        }
    }
}
