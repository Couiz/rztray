//! Owned synchronous WinHTTP handles and bounded input/output buffers.

use crate::{last_error, wide};
use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpQueryOption, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT,
    WINHTTP_OPTION_REDIRECT_POLICY,
};

/// A WinHTTP handle, closed when dropped. Handles stay on their creator's thread.
struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only successful WinHTTP creation calls construct a Handle; it is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn open(agent: &str) -> Result<Handle, u32> {
    let agent = wide(agent);
    // SAFETY: agent is terminated and live for the call; null proxy names select automatic proxy.
    let h = unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    };
    if h.is_null() {
        Err(last_error())
    } else {
        Ok(Handle(h))
    }
}

impl Handle {
    fn set_timeouts(&self, resolve: i32, connect: i32, send: i32, receive: i32) -> Result<(), u32> {
        // SAFETY: self owns a live WinHTTP handle; numeric timeout values are accepted by WinHTTP.
        if unsafe { WinHttpSetTimeouts(self.0, resolve, connect, send, receive) } == 0 {
            Err(last_error())
        } else {
            Ok(())
        }
    }

    fn connect(&self, host: &str, port: u16) -> Result<Handle, u32> {
        let host = wide(host);
        // SAFETY: self owns a live handle and host is a live terminated string; an incompatible handle fails.
        let h = unsafe { WinHttpConnect(self.0, host.as_ptr(), port, 0) };
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Handle(h))
        }
    }

    fn request(&self, verb: &str, path: &str, secure: bool) -> Result<Handle, u32> {
        let (verb, path) = (wide(verb), wide(path));
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        // SAFETY: self owns a live handle; strings are terminated and null optional strings are allowed.
        let h = unsafe {
            WinHttpOpenRequest(
                self.0,
                verb.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            )
        };
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Handle(h))
        }
    }

    fn set_u32(&self, option: u32, value: u32) -> bool {
        // These are the only options used by rztray and all take one u32 by value.
        if !matches!(
            option,
            WINHTTP_OPTION_REDIRECT_POLICY
                | WINHTTP_OPTION_DISABLE_FEATURE
                | WINHTTP_OPTION_AUTOLOGON_POLICY
                | WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT
                | WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS
        ) {
            return false;
        }
        // SAFETY: the allowed options all take a four-byte value, which is live during the call.
        unsafe {
            WinHttpSetOption(
                self.0,
                option,
                (&value as *const u32).cast(),
                size_of::<u32>() as u32,
            ) != 0
        }
    }

    fn query_u32(&self, option: u32) -> Option<u32> {
        if !matches!(
            option,
            WINHTTP_OPTION_REDIRECT_POLICY | WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS
        ) {
            return None;
        }
        let mut value = 0u32;
        let mut len = size_of::<u32>() as u32;
        // SAFETY: this allowed option returns a u32 and `len` bounds the writable output.
        let ok = unsafe {
            WinHttpQueryOption(self.0, option, (&mut value as *mut u32).cast(), &mut len)
        } != 0;
        (ok && len <= size_of::<u32>() as u32).then_some(value)
    }

    fn send(&self) -> Result<(), u32> {
        // SAFETY: self owns a live handle; all optional buffers are absent with zero lengths.
        if unsafe { WinHttpSendRequest(self.0, null(), 0, null(), 0, 0, 0) } == 0 {
            Err(last_error())
        } else {
            Ok(())
        }
    }

    fn receive(&self) -> Result<(), u32> {
        // SAFETY: self owns a live handle; null optional response data is allowed.
        if unsafe { WinHttpReceiveResponse(self.0, null_mut()) } == 0 {
            Err(last_error())
        } else {
            Ok(())
        }
    }

    fn query_status(&self, query: u32) -> Option<u16> {
        use windows_sys::Win32::Networking::WinHttp::{
            WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
        };
        if query != WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER {
            return None;
        }
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        // SAFETY: this query returns a u32 and `len` bounds the writable output.
        let ok = unsafe {
            WinHttpQueryHeaders(
                self.0,
                query,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut(),
            )
        } != 0;
        (ok && len <= size_of::<u32>() as u32).then_some(status.min(u16::MAX as u32) as u16)
    }

    /// Query a UTF-16 response header into a caller-owned buffer, returning units written.
    fn query_header(&self, query: u32, buf: &mut [u16]) -> Result<usize, u32> {
        if buf.is_empty() {
            return Err(87);
        }
        use windows_sys::Win32::Networking::WinHttp::{
            WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_LOCATION,
        };
        if !matches!(query, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_LOCATION) {
            return Err(87);
        }
        let bytes = u32::try_from(buf.len().checked_mul(2).ok_or(87u32)?).map_err(|_| 87u32)?;
        let mut len = bytes;
        // SAFETY: this query writes at most `bytes` to a live writable buffer; lengths are checked below.
        if unsafe {
            WinHttpQueryHeaders(
                self.0,
                query,
                null(),
                buf.as_mut_ptr().cast(),
                &mut len,
                null_mut(),
            )
        } == 0
        {
            return Err(last_error());
        }
        if len > bytes || len % 2 != 0 {
            return Err(87);
        }
        Ok(len as usize / 2)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, u32> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(buf.len()).map_err(|_| 87u32)?;
        let mut read = 0u32;
        // SAFETY: `len` matches this live writable byte slice and `read` is writable.
        if unsafe { WinHttpReadData(self.0, buf.as_mut_ptr().cast(), len, &mut read) } == 0 {
            return Err(last_error());
        }
        if read > len {
            return Err(87);
        }
        Ok(read as usize)
    }
}

/// A request owns its connection and session until its own handle is closed.
/// Field order closes them in request, connection, session order.
pub struct Request {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

pub fn open_request(
    agent: &str,
    host: &str,
    port: u16,
    verb: &str,
    path: &str,
    secure: bool,
    timeouts: (i32, i32, i32, i32),
) -> Result<Request, u32> {
    let session = open(agent)?;
    session.set_timeouts(timeouts.0, timeouts.1, timeouts.2, timeouts.3)?;
    let connection = session.connect(host, port)?;
    let request = connection.request(verb, path, secure)?;
    Ok(Request {
        request,
        _connection: connection,
        _session: session,
    })
}

impl Request {
    pub fn set_u32(&self, option: u32, value: u32) -> bool {
        self.request.set_u32(option, value)
    }
    pub fn query_u32(&self, option: u32) -> Option<u32> {
        self.request.query_u32(option)
    }
    pub fn send(&self) -> Result<(), u32> {
        self.request.send()
    }
    pub fn receive(&self) -> Result<(), u32> {
        self.request.receive()
    }
    pub fn query_status(&self, query: u32) -> Option<u16> {
        self.request.query_status(query)
    }
    pub fn query_header(&self, query: u32, buf: &mut [u16]) -> Result<usize, u32> {
        self.request.query_header(query, buf)
    }
    pub fn read(&self, buf: &mut [u8]) -> Result<usize, u32> {
        self.request.read(buf)
    }
}
