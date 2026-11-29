//! Synchronous and overlapped file I/O. A pending buffer stays owned here.

use std::io;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{
    ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::{Event, Handle};

fn len(n: usize) -> io::Result<u32> {
    u32::try_from(n).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "buffer too long"))
}

impl Handle {
    pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.require_synchronous()?;
        let mut n = 0u32;
        // SAFETY: The writable slice and its length stay valid through this
        // synchronous call; the handle is live, synchronous and exclusively borrowed.
        let ok = unsafe {
            ReadFile(
                self.raw(),
                buf.as_mut_ptr(),
                len(buf.len())?,
                &mut n,
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }

    pub fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.require_synchronous()?;
        let mut n = 0u32;
        // SAFETY: The slice and its length stay valid through this
        // synchronous call; the handle is live, synchronous and exclusively borrowed.
        let ok = unsafe {
            WriteFile(
                self.raw(),
                buf.as_ptr(),
                len(buf.len())?,
                &mut n,
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }

    pub(super) fn require_synchronous(&self) -> io::Result<()> {
        if self.overlapped {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an overlapped handle needs an owned completion event",
            ))
        } else {
            Ok(())
        }
    }
}

/// One file and its private completion event. Every operation finishes or
/// cancels and reaps its request before the exclusive borrow ends.
///
/// ```compile_fail
/// fn signal(file: &rzsys::dev::OverlappedFile) {
///     file.event.set();
/// }
/// ```
///
/// ```compile_fail
/// fn read(file: &rzsys::dev::OverlappedFile, bytes: &mut [u8]) {
///     file.read_overlapped(0, bytes).unwrap();
/// }
/// ```
pub struct OverlappedFile {
    // Drop the event before the file, as the original device transports did.
    pub(super) event: Event,
    pub(super) handle: Handle,
}

impl OverlappedFile {
    pub fn new(handle: Handle) -> io::Result<Self> {
        if !handle.overlapped {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the handle was not opened for overlapped I/O",
            ));
        }
        let event = Event::new()?;
        Ok(Self { event, handle })
    }

    fn overlapped(
        &mut self,
        ms: u32,
        start: impl FnOnce(windows_sys::Win32::Foundation::HANDLE, *mut OVERLAPPED) -> i32,
    ) -> io::Result<Option<usize>> {
        let mut ov = OVERLAPPED {
            hEvent: self.event.0.raw(),
            ..Default::default()
        };
        self.event.reset();
        if start(self.handle.raw(), &mut ov) == 0 {
            // SAFETY: GetLastError has no pointer arguments.
            let e = crate::last_error();
            if e != ERROR_IO_PENDING {
                return Err(io::Error::from_raw_os_error(e as i32));
            }
        }
        let waited = self.event.wait(ms);
        if waited != WAIT_OBJECT_0 {
            // SAFETY: The overlapped request belongs to this live handle.
            unsafe { CancelIoEx(self.handle.raw(), &ov) };
        }
        // Waits for the I/O to finish: at once after the event, and after
        // a cancel until the driver is done with the buffer.
        let mut n = 0u32;
        // SAFETY: The event is private and this exclusive borrow permits only
        // this request to signal it. The blocking result call therefore waits
        // for this request (including cancellation) to release ov and its buffer.
        if unsafe { GetOverlappedResult(self.handle.raw(), &ov, &mut n, 1) } != 0 {
            return Ok(Some(n as usize));
        }
        let e = io::Error::last_os_error();
        if waited == WAIT_TIMEOUT && e.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) {
            Ok(None)
        } else {
            Err(e)
        }
    }

    pub fn read_overlapped(&mut self, ms: u32, buf: &mut [u8]) -> io::Result<Option<usize>> {
        let n = len(buf.len())?;
        self.overlapped(ms, |handle, ov| {
            // SAFETY: `overlapped` waits for completion or cancellation before
            // returning, so this writable slice cannot be released early.
            unsafe { ReadFile(handle, buf.as_mut_ptr(), n, null_mut(), ov) }
        })
    }

    pub fn write_overlapped(&mut self, ms: u32, buf: &[u8]) -> io::Result<Option<usize>> {
        let n = len(buf.len())?;
        self.overlapped(ms, |handle, ov| {
            // SAFETY: `overlapped` waits for completion or cancellation before
            // returning, so this slice cannot be released early.
            unsafe { WriteFile(handle, buf.as_ptr(), n, null_mut(), ov) }
        })
    }
}

/// One owned overlapped read, including its stable buffer and event.
/// Its completion event cannot be signaled by a safe caller:
///
/// ```compile_fail
/// fn signal(port: &rzsys::dev::ReadPort) {
///     port.signal.set();
/// }
/// ```
pub struct ReadPort {
    handle: Handle,
    signal: Event,
    ov: Box<OVERLAPPED>,
    buf: Vec<u8>,
    pending: bool,
}

impl ReadPort {
    pub fn new(handle: Handle, len: usize) -> io::Result<Self> {
        if !handle.overlapped {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the handle was not opened for overlapped I/O",
            ));
        }
        let signal = Event::new()?;
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the collection has no input reports",
            ));
        }
        Ok(Self {
            handle,
            signal,
            ov: Box::new(OVERLAPPED::default()),
            buf: vec![0; len],
            pending: false,
        })
    }

    /// Waits on the stop event followed by each port's private completion
    /// event. No completion event is exposed to safe callers for signaling.
    pub fn wait_any(stop: &Event, ports: &[Self], ms: u32) -> u32 {
        let mut handles = Vec::with_capacity(ports.len() + 1);
        handles.push(stop.0.raw());
        handles.extend(ports.iter().map(|p| p.signal.0.raw()));
        // SAFETY: The borrowed stop and port events stay live for the wait.
        unsafe {
            windows_sys::Win32::System::Threading::WaitForMultipleObjects(
                handles.len() as u32,
                handles.as_ptr(),
                0,
                ms,
            )
        }
    }

    pub fn start(&mut self) -> io::Result<()> {
        if self.pending {
            return Ok(());
        }
        *self.ov = OVERLAPPED::default();
        self.ov.hEvent = self.signal.0.raw();
        let n = len(self.buf.len())?;
        // SAFETY: The buffer and boxed OVERLAPPED retain stable addresses
        // until `finish` or Drop completes cancellation.
        let ok = unsafe {
            ReadFile(
                self.handle.raw(),
                self.buf.as_mut_ptr(),
                n,
                null_mut(),
                &mut *self.ov,
            )
        };
        // Done at once or pending: either way the event tells.
        // SAFETY: GetLastError has no pointer arguments.
        if ok == 0 && crate::last_error() != ERROR_IO_PENDING {
            return Err(io::Error::last_os_error());
        }
        self.pending = true;
        Ok(())
    }

    pub fn finish(&mut self) -> io::Result<Vec<u8>> {
        let mut n = 0u32;
        // SAFETY: The pending operation owns both the buffer and OVERLAPPED.
        let ok = unsafe { GetOverlappedResult(self.handle.raw(), &*self.ov, &mut n, 0) };
        if ok == 0 {
            let error = io::Error::last_os_error();
            // A completed error has released the buffer. Only an unfinished
            // read must keep start() from replacing its OVERLAPPED and buffer.
            self.pending = error.raw_os_error() == Some(ERROR_IO_INCOMPLETE as i32);
            return Err(error);
        }
        self.pending = false;
        Ok(self.buf[..(n as usize).min(self.buf.len())].to_vec())
    }
}

impl Drop for ReadPort {
    fn drop(&mut self) {
        if self.pending {
            // Waits until the system has let go of the buffer.
            // SAFETY: Both the OVERLAPPED and its buffer remain live here.
            unsafe { CancelIoEx(self.handle.raw(), &*self.ov) };
            let mut n = 0u32;
            // SAFETY: This port's event is private and only its one pending
            // read can signal it. The blocking call reaps that request before
            // the owned OVERLAPPED, buffer, event and handle are dropped.
            unsafe { GetOverlappedResult(self.handle.raw(), &*self.ov, &mut n, 1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{
        ERROR_PIPE_CONNECTED, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_INBOUND};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    fn pipe() -> (Handle, Handle) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            r"\\.\pipe\rzsys-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let w = crate::wide(name.as_str());
        // SAFETY: The terminated name and null optional security pointer live
        // through the call; scalar flags create a local asynchronous pipe.
        let raw = unsafe {
            CreateNamedPipeW(
                w.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64,
                64,
                0,
                null(),
            )
        };
        assert_ne!(raw, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
        let server = Handle {
            raw,
            overlapped: true,
        };
        let client = Handle::open_shared(&name, GENERIC_WRITE, 0).unwrap();
        let event = Event::new().unwrap();
        let mut ov = OVERLAPPED {
            hEvent: event.0.raw(),
            ..Default::default()
        };
        // SAFETY: The client already connected, so this returns synchronously
        // with ERROR_PIPE_CONNECTED and retains no pointer to ov or event.
        let ok = unsafe { ConnectNamedPipe(server.raw(), &mut ov) };
        assert_eq!(ok, 0);
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(ERROR_PIPE_CONNECTED as i32)
        );
        (server, client)
    }

    #[test]
    fn pending_and_completed_read_errors_allow_the_right_next_operation() {
        let (handle, mut client) = pipe();
        let mut port = ReadPort::new(handle, 64).unwrap();
        port.start().unwrap();
        assert_eq!(
            port.finish().unwrap_err().raw_os_error(),
            Some(ERROR_IO_INCOMPLETE as i32)
        );
        assert!(port.pending);
        // SAFETY: Cancel this test's real pending read, keeping all its storage
        // alive until the private event reports completion below.
        assert_ne!(unsafe { CancelIoEx(port.handle.raw(), &*port.ov) }, 0);
        assert_eq!(port.signal.wait(1000), WAIT_OBJECT_0);
        assert_eq!(
            port.finish().unwrap_err().raw_os_error(),
            Some(ERROR_OPERATION_ABORTED as i32)
        );
        assert!(!port.pending);
        port.start().unwrap();
        client.write(b"next read").unwrap();
        assert_eq!(
            ReadPort::wait_any(&Event::new().unwrap(), std::slice::from_ref(&port), 1000),
            WAIT_OBJECT_0 + 1
        );
        assert_eq!(port.finish().unwrap(), b"next read");
    }

    #[test]
    fn timeout_reaps_the_read_before_the_event_and_buffer_are_reused() {
        let (handle, mut client) = pipe();
        let mut file = OverlappedFile::new(handle).unwrap();
        let mut buf = [0u8; 16];
        assert_eq!(file.read_overlapped(0, &mut buf).unwrap(), None);
        client.write(b"finished").unwrap();
        assert_eq!(file.read_overlapped(1000, &mut buf).unwrap(), Some(8));
        assert_eq!(&buf[..8], b"finished");
    }

    #[test]
    fn synchronous_read_and_write_reject_an_overlapped_handle() {
        let (mut handle, _client) = pipe();
        assert_eq!(
            handle.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            handle.write(&[0]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn gatt_rejects_an_overlapped_handle_before_any_bluetooth_call() {
        let (handle, _client) = pipe();
        assert_eq!(
            crate::dev::GattFile::new(handle).err().unwrap().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn only_the_stop_event_can_be_shared_for_signaling() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Event>();
        let stop = Event::new().unwrap();
        stop.set();
        assert_eq!(ReadPort::wait_any(&stop, &[], 0), WAIT_OBJECT_0);
    }
}
