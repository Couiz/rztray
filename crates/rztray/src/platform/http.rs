//! The update check's one request, through WinHTTP: a HEAD over HTTPS
//! that returns the status and the `Location` header, nothing else.
//!
//! Redirects are not followed, cookies are neither kept nor sent, no
//! credentials are sent (not to a proxy either), and the only header
//! added is the `User-Agent` the caller gives. The system's proxy
//! settings are used (automatic proxy). Each stage has its own timeout,
//! and WinHTTP's limit for the complete response headers is set to
//! [`HEADERS_MS`] (its default is 90 s); neither is an overall deadline.
//! WinHTTP is used synchronously, on the
//! caller's thread, and every handle is created, used and closed on it,
//! in order. What that bounds and what it does not: see [`request`].
//!
//! Also the download of a release's assets ([`Release`], over the module
//! `download`), which follows a redirect itself, only to a host GitHub
//! serves release files from (`update::install::redirect`), and streams
//! to a file with a size limit. Not in the demo.

use rzsys::os::http::{self, Request as Handle};
use windows_sys::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_TIMEOUT, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
    WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION,
    WINHTTP_QUERY_STATUS_CODE,
};

use crate::update::Fetched;

/// Resolving, connecting, sending and receiving, each (milliseconds).
const RESOLVE_MS: i32 = 2_500;
const CONNECT_MS: i32 = 2_500;
const SEND_MS: i32 = 2_500;
const RECEIVE_MS: i32 = 2_500;
/// Receiving the complete response headers.
const HEADERS_MS: u32 = 5_000;

/// How the request is made: only HTTPS outside the tests.
#[derive(Clone, Copy)]
enum Scheme {
    Https,
    /// Plain HTTP, for the tests' local server only.
    #[cfg(test)]
    Http,
}

/// What the last call's failure was.
fn failure(code: u32) -> Fetched {
    if code == ERROR_WINHTTP_TIMEOUT {
        Fetched::TimedOut
    } else {
        Fetched::Failed
    }
}

fn set_u32(h: &Handle, option: u32, value: u32) -> bool {
    h.set_u32(option, value)
}

/// The check's options: no redirect followed, no cookies, no
/// authentication or automatic logon, the headers' timeout.
const HEAD_OPTIONS: [(u32, u32); 4] = [
    (
        WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    ),
    (
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION,
    ),
    (
        WINHTTP_OPTION_AUTOLOGON_POLICY,
        WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
    ),
    (WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, HEADERS_MS),
];

/// `HEAD https://<host><path>` with `user_agent`. Blocks; run it on a
/// worker (see [`request`] for how long).
pub fn head(host: &str, path: &str, user_agent: &str) -> Fetched {
    request(
        Scheme::Https,
        host,
        INTERNET_DEFAULT_HTTPS_PORT,
        path,
        user_agent,
    )
}

/// A request with its connection and session, closed in this order by rzsys.
struct Opened {
    request: Handle,
}

/// Where a request goes and who asks: the scheme (only HTTPS outside the
/// tests), the host, its port, the path and the `User-Agent`.
#[derive(Clone, Copy)]
struct Target<'a> {
    scheme: Scheme,
    host: &'a str,
    port: u16,
    path: &'a str,
    user_agent: &'a str,
}

/// Opens a `verb` request to `t`, with the timeouts set on its session;
/// not sent.
fn open(t: Target, verb: &str) -> Result<Opened, Fetched> {
    let secure = match t.scheme {
        Scheme::Https => true,
        #[cfg(test)]
        Scheme::Http => false,
    };
    let request = http::open_request(
        t.user_agent,
        t.host,
        t.port,
        verb,
        t.path,
        secure,
        (RESOLVE_MS, CONNECT_MS, SEND_MS, RECEIVE_MS),
    )
    .map_err(failure)?;
    Ok(Opened { request })
}

/// [`open`], every one of `options` set (without one, the request is not
/// the one documented, or not bounded as said: refused), sent, and its
/// response headers received.
fn send(t: Target, verb: &str, options: &[(u32, u32)]) -> Result<Opened, Fetched> {
    let opened = open(t, verb)?;
    if !options
        .iter()
        .all(|&(option, value)| set_u32(&opened.request, option, value))
    {
        return Err(Fetched::Failed);
    }
    opened.request.send().map_err(failure)?;
    opened.request.receive().map_err(failure)?;
    Ok(opened)
}

/// The final response's status.
fn status(request: &Handle) -> Option<u16> {
    request.query_status(WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER)
}

/// The request, on the calling thread.
///
/// What is bounded: WinHTTP's own timeouts, which are supported settings
/// (resolve, connect, send and receive, 2.5 s each, and the complete
/// response headers, [`HEADERS_MS`]), end a server or proxy that stops
/// answering: a silent server fails after about 4 s, an unreachable
/// address after about 3 to 7 s.
///
/// What is not: a server or intercepting proxy that keeps sending its
/// response a few bytes at a time can keep this call blocked for longer,
/// as long as it keeps sending (one byte a second for 66 bytes held it
/// for 68 s, and the reviewer saw 40 s). There is no overall
/// deadline: WinHTTP does not support closing a handle while another
/// thread waits in a synchronous call on it, so nothing tries to. The
/// thread blocked here is idle, holds nothing shared, is never waited
/// for, and ends with the process; no second request starts while it
/// runs (`update::WorkerSlot`), and the UI shows "Could not check" after
/// `update::CHECK_LIMIT_MS` (30 s) whatever happens here.
fn request(scheme: Scheme, host: &str, port: u16, path: &str, user_agent: &str) -> Fetched {
    let t = Target {
        scheme,
        host,
        port,
        path,
        user_agent,
    };
    let opened = match send(t, "HEAD", &HEAD_OPTIONS) {
        Ok(o) => o,
        Err(f) => return f,
    };
    let Some(status) = status(&opened.request) else {
        return Fetched::Failed;
    };
    // A longer Location is not GitHub's: none.
    let mut buf = [0u16; 1024];
    let location = opened
        .request
        .query_header(WINHTTP_QUERY_LOCATION, &mut buf)
        .ok()
        .map(|n| String::from_utf16_lossy(&buf[..n]));
    Fetched::Answer { status, location }
}

// ---- downloads ---------------------------------------------------------------------

/// A release asset's download: a GET whose redirects are followed (GitHub
/// sends the bytes from another host), streamed to a file while hashed,
/// with a size limit. The app reaches it only through [`Release`].
///
/// Like the check: no cookies, no credentials or authentication (not to
/// a proxy either), the same `User-Agent`, the system's proxy, the same
/// timeouts. Redirects: WinHTTP follows none. [`download::get`] reads
/// where one points and asks there itself, at most
/// [`download::MAX_REDIRECTS`] times, and only over HTTPS on a host
/// `update::install::redirect` allows (github.com and GitHub's file
/// hosts): no other host is ever asked, and any other redirect fails the
/// download as a status other than 200.
///
/// What is bounded and what is not, as for [`request`]: each stage and
/// each read has its timeout (2.5 s; the response headers [`HEADERS_MS`]),
/// so a server that stops sending fails the download, and the size is
/// capped. A download has no overall deadline either: a server that
/// keeps sending slowly keeps it going, up to the size limit, for as
/// long as it sends. It runs synchronously on the caller's thread, and
/// nothing can cancel it from another thread.
#[cfg(any(test, not(feature = "demo")))]
mod download {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::Path;

    use windows_sys::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_HEADER_NOT_FOUND, WINHTTP_QUERY_CONTENT_LENGTH,
    };

    use super::*;
    use crate::update::install::{redirect, DownloadError, Downloaded, Failed, Redirect};
    use crate::update::sha256::Sha256;

    /// GitHub redirects once, to the host that serves the bytes.
    pub const MAX_REDIRECTS: u32 = 3;

    /// How much is read at a time.
    const CHUNK: usize = 64 * 1024;

    /// The longest `Location` followed, in UTF-16 units: GitHub's, a
    /// signed URL, is about 1000.
    const LOCATION: usize = 4096;

    /// A download's options, the check's: no redirect followed by WinHTTP
    /// ([`get`] follows the ones it accepts itself), no cookies, no
    /// authentication or automatic logon, the headers' timeout.
    pub const OPTIONS: [(u32, u32); 4] = HEAD_OPTIONS;

    fn failed(f: Fetched) -> DownloadError {
        match f {
            Fetched::TimedOut => DownloadError::TimedOut,
            _ => DownloadError::Network,
        }
    }

    /// The final response's `Content-Length`: `Ok(None)` without one,
    /// `Err` when it is not a plain number.
    fn content_length(request: &Handle) -> Result<Option<u64>, DownloadError> {
        let mut buf = [0u16; 32];
        let n = match request.query_header(WINHTTP_QUERY_CONTENT_LENGTH, &mut buf) {
            Ok(n) => n,
            Err(ERROR_WINHTTP_HEADER_NOT_FOUND) => return Ok(None),
            Err(_) => return Err(DownloadError::Network),
        };
        let text = String::from_utf16_lossy(&buf[..n]);
        let digits =
            !text.is_empty() && text.len() <= 18 && text.bytes().all(|b| b.is_ascii_digit());
        match digits.then(|| text.parse().ok()).flatten() {
            Some(n) => Ok(Some(n)),
            None => Err(DownloadError::Network),
        }
    }

    /// Where the redirect `request` answered with leads, when it may be
    /// followed: the host, its port and the path to ask next. Outside the
    /// tests that is [`redirect`]'s answer, over HTTPS on its port.
    fn next(t: Target, request: &Handle) -> Option<(Redirect, u16)> {
        let mut buf = vec![0u16; LOCATION];
        let n = request
            .query_header(WINHTTP_QUERY_LOCATION, &mut buf)
            .ok()?;
        let location = String::from_utf16(&buf[..n]).ok()?;
        match t.scheme {
            Scheme::Https => redirect(t.host, &location).map(|r| (r, INTERNET_DEFAULT_HTTPS_PORT)),
            #[cfg(test)]
            Scheme::Http => local_redirect(t, &location),
        }
    }

    /// The tests' servers, plain HTTP on 127.0.0.1, redirect to each
    /// other: `http://127.0.0.1:<port>/...`, or a path on the same one.
    #[cfg(test)]
    fn local_redirect(t: Target, location: &str) -> Option<(Redirect, u16)> {
        let (port, path) = match location.strip_prefix("http://127.0.0.1:") {
            Some(rest) => {
                let (port, path) = rest.split_at(rest.find('/')?);
                (port.parse().ok()?, path)
            }
            None if location.starts_with('/') && !location.starts_with("//") => (t.port, location),
            None => return None,
        };
        let to = Redirect {
            host: t.host.to_string(),
            path: path.to_string(),
        };
        Some((to, port))
    }

    /// GETs `t` and hands the body to `sink` piece by piece: at most `max`
    /// bytes (a larger `Content-Length` is refused before reading), and
    /// all of `Content-Length` when there is one. Returns the length.
    ///
    /// A redirect is followed here, not by WinHTTP: at most
    /// [`MAX_REDIRECTS`] of them, each only to where [`next`] allows. One
    /// that is not allowed is the download's final status; one more than
    /// allowed fails it like a broken transfer.
    pub fn get(
        t: Target,
        max: u64,
        sink: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
    ) -> Result<u64, DownloadError> {
        let mut hop: Option<(Redirect, u16)> = None;
        for _ in 0..=MAX_REDIRECTS {
            let now = match &hop {
                Some((to, port)) => Target {
                    host: &to.host,
                    port: *port,
                    path: &to.path,
                    ..t
                },
                None => t,
            };
            let opened = send(now, "GET", &OPTIONS).map_err(failed)?;
            match status(&opened.request) {
                Some(200) => return body(&opened.request, max, sink),
                Some(404 | 410) => return Err(DownloadError::NotFound),
                Some(s @ (301 | 302 | 303 | 307 | 308)) => {
                    let to = next(now, &opened.request).ok_or(DownloadError::Status(s))?;
                    hop = Some(to);
                }
                Some(s) => return Err(DownloadError::Status(s)),
                None => return Err(DownloadError::Network),
            }
        }
        Err(DownloadError::Network)
    }

    /// The body of the 200 answered on `request`, to `sink`: see [`get`].
    fn body(
        request: &Handle,
        max: u64,
        sink: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
    ) -> Result<u64, DownloadError> {
        let announced = content_length(request)?;
        if announced.is_some_and(|n| n > max) {
            return Err(DownloadError::TooLarge);
        }
        let mut buf = vec![0u8; CHUNK];
        let mut total = 0u64;
        loop {
            let read = request.read(&mut buf).map_err(|e| failed(failure(e)))?;
            if read == 0 {
                break;
            }
            total += read as u64;
            if total > max {
                return Err(DownloadError::TooLarge);
            }
            sink(&buf[..read]).map_err(|e| DownloadError::File(e.kind()))?;
        }
        match announced {
            Some(n) if n != total => Err(DownloadError::Short),
            _ => Ok(total),
        }
    }

    /// [`get`] into a file created new at `dest` (never over an existing
    /// one, which is left as it was), hashed on the way and flushed to
    /// disk. After a failure the file is removed, best effort: if that
    /// fails too, [`Failed::left`] names it.
    pub fn get_file(t: Target, dest: &Path, max: u64) -> Result<Downloaded, Failed<DownloadError>> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
            .map_err(|e| DownloadError::File(e.kind()))?;
        let mut hash = Sha256::new();
        let got = get(t, max, &mut |b| {
            hash.update(b);
            file.write_all(b)
        })
        .and_then(|n| {
            file.sync_all()
                .map(|()| n)
                .map_err(|e| DownloadError::File(e.kind()))
        });
        drop(file);
        match got {
            Ok(bytes) => Ok(Downloaded {
                bytes,
                sha256: hash.finish(),
            }),
            Err(error) => {
                let left = match fs::remove_file(dest) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => vec![dest.to_path_buf()],
                    _ => Vec::new(),
                };
                Err(Failed { error, left })
            }
        }
    }

    /// For the live tests against other repositories.
    #[cfg(test)]
    fn https<'a>(host: &'a str, path: &'a str, user_agent: &'a str) -> Target<'a> {
        Target {
            scheme: Scheme::Https,
            host,
            port: INTERNET_DEFAULT_HTTPS_PORT,
            path,
            user_agent,
        }
    }

    /// `GET https://<host><path>` to a new file at `dest`, at most `max`
    /// bytes. Blocks (see the module's notes for how long).
    #[cfg(test)]
    pub fn download(
        host: &str,
        path: &str,
        user_agent: &str,
        dest: &Path,
        max: u64,
    ) -> Result<Downloaded, Failed<DownloadError>> {
        get_file(https(host, path, user_agent), dest, max)
    }

    /// `GET https://<host><path>` into memory, at most `max` bytes.
    #[cfg(test)]
    pub fn download_bytes(
        host: &str,
        path: &str,
        user_agent: &str,
        max: u64,
    ) -> Result<Vec<u8>, DownloadError> {
        let mut body = Vec::new();
        get(https(host, path, user_agent), max, &mut |b| {
            body.extend_from_slice(b);
            Ok(())
        })?;
        Ok(body)
    }
}

/// The downloader an install uses: it fetches the assets of one release,
/// `https://github.com/<REPO>/releases/download/vX.Y.Z/<asset>` for the
/// fixed asset names, and refuses any other path. Where it asks first is
/// fixed when it is made: [`crate::update::HOST`] over HTTPS outside the
/// tests, whatever its callers ask. From there it goes only where
/// `update::install::redirect` lets a redirect lead.
#[cfg(any(test, not(feature = "demo")))]
pub struct Release {
    version: crate::update::Version,
    scheme: Scheme,
    host: &'static str,
    port: u16,
}

#[cfg(any(test, not(feature = "demo")))]
impl Release {
    /// The release `v` on github.com.
    pub fn new(v: &crate::update::Version) -> Release {
        Release {
            version: v.clone(),
            scheme: Scheme::Https,
            host: crate::update::HOST,
            port: INTERNET_DEFAULT_HTTPS_PORT,
        }
    }

    /// The release `v` on a test server: plain HTTP on 127.0.0.1.
    #[cfg(test)]
    fn local(v: &crate::update::Version, port: u16) -> Release {
        Release {
            version: v.clone(),
            scheme: Scheme::Http,
            host: "127.0.0.1",
            port,
        }
    }

    /// The request for `path`, if it is one of the release's assets, and
    /// the asset's own limit when lower than `max`.
    fn target<'a>(
        &'a self,
        path: &'a str,
        user_agent: &'a str,
        max: u64,
    ) -> Result<(Target<'a>, u64), crate::update::install::DownloadError> {
        use crate::update::install::{asset_path, Asset, DownloadError};
        let asset = [Asset::Sums, Asset::Rztray, Asset::Rzctl]
            .into_iter()
            .find(|&a| asset_path(&self.version, a) == path)
            .ok_or(DownloadError::Refused)?;
        let t = Target {
            scheme: self.scheme,
            host: self.host,
            port: self.port,
            path,
            user_agent,
        };
        Ok((t, max.min(asset.max())))
    }
}

#[cfg(any(test, not(feature = "demo")))]
impl crate::update::install::Downloader for Release {
    fn bytes(
        &mut self,
        path: &str,
        max: u64,
    ) -> Result<Vec<u8>, crate::update::install::DownloadError> {
        let ua = crate::update::user_agent();
        let (t, max) = self.target(path, &ua, max)?;
        let mut body = Vec::new();
        download::get(t, max, &mut |b| {
            body.extend_from_slice(b);
            Ok(())
        })?;
        Ok(body)
    }

    fn file(
        &mut self,
        path: &str,
        dest: &std::path::Path,
        max: u64,
    ) -> Result<
        crate::update::install::Downloaded,
        crate::update::install::Failed<crate::update::install::DownloadError>,
    > {
        let ua = crate::update::user_agent();
        let (t, max) = self.target(path, &ua, max)?;
        download::get_file(t, dest, max)
    }
}

/// [`request`] against local servers (plain HTTP on 127.0.0.1), and the
/// live check of [`head`] against GitHub (needs the internet; run with
/// `--ignored`). Windows only, like the module.
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    /// How long a test server waits for the connection, and the longest
    /// it waits on it: no server thread outlives its test by more.
    const SERVER_WAIT: Duration = Duration::from_secs(10);

    /// A server on 127.0.0.1 that takes one connection and hands it to
    /// `serve`; joined by [`Server::join`].
    struct Server {
        port: u16,
        thread: JoinHandle<()>,
    }

    impl Server {
        fn new(serve: impl FnOnce(TcpStream) + Send + 'static) -> Server {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            // Polled, so that accepting gives up when no client comes.
            listener.set_nonblocking(true).unwrap();
            let thread = thread::spawn(move || {
                let start = Instant::now();
                while start.elapsed() < SERVER_WAIT {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            stream.set_read_timeout(Some(SERVER_WAIT)).unwrap();
                            stream.set_write_timeout(Some(SERVER_WAIT)).unwrap();
                            serve(stream);
                            return;
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => return,
                    }
                }
            });
            Server { port, thread }
        }

        /// Waits for the server to end; a panic in it fails the test.
        fn join(self) {
            self.thread.join().unwrap();
        }
    }

    /// The request's head, as received.
    fn read_request(s: &mut TcpStream) -> String {
        let mut got = Vec::new();
        let mut byte = [0u8; 1];
        while !got.ends_with(b"\r\n\r\n") {
            match s.read(&mut byte) {
                Ok(1) => got.push(byte[0]),
                _ => break,
            }
        }
        String::from_utf8_lossy(&got).into_owned()
    }

    /// Holds the connection open, saying nothing, until the client closes
    /// it (or the read times out).
    fn until_closed(s: &mut TcpStream) {
        let mut buf = [0u8; 256];
        while let Ok(n) = s.read(&mut buf) {
            if n == 0 {
                break;
            }
        }
    }

    /// After a complete answer: WinHTTP may keep the connection for
    /// reuse, so the server waits a moment for it to close, then ends.
    fn linger(s: &mut TcpStream) {
        s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        until_closed(s);
    }

    fn local(server: &Server) -> (Fetched, Duration) {
        let start = Instant::now();
        let r = request(
            Scheme::Http,
            "127.0.0.1",
            server.port,
            "/o/r/releases/latest",
            "rztray/test",
        );
        (r, start.elapsed())
    }

    #[test]
    fn a_redirect_gives_its_status_and_location() {
        let (tx, sent) = mpsc::channel();
        let server = Server::new(move |mut s| {
            tx.send(read_request(&mut s)).unwrap();
            let _ = s.write_all(
                b"HTTP/1.1 302 Found\r\nLocation: https://example.invalid/o/r/releases/tag/v1.2.3\r\nContent-Length: 0\r\n\r\n",
            );
            linger(&mut s);
        });
        let (r, took) = local(&server);
        println!("normal: {r:?} after {took:?}");
        assert_eq!(
            r,
            Fetched::Answer {
                status: 302,
                location: Some("https://example.invalid/o/r/releases/tag/v1.2.3".into()),
            }
        );
        assert!(took < Duration::from_secs(2), "{took:?}");
        server.join();
        let sent = sent.recv().unwrap();
        assert!(
            sent.starts_with("HEAD /o/r/releases/latest HTTP/1.1\r\n"),
            "{sent}"
        );
        assert!(sent.contains("\r\nUser-Agent: rztray/test\r\n"), "{sent}");
        let lower = sent.to_ascii_lowercase();
        assert!(!lower.contains("cookie") && !lower.contains("authorization"));
    }

    #[test]
    fn a_silent_server_times_out() {
        let server = Server::new(|mut s| {
            read_request(&mut s);
            until_closed(&mut s);
        });
        let (r, took) = local(&server);
        println!("silent: {r:?} after {took:?}");
        assert!(matches!(r, Fetched::TimedOut | Fetched::Failed), "{r:?}");
        // The headers' timeout, 5 s at most, and some slack.
        assert!(took < Duration::from_secs(8), "{took:?}");
        server.join();
    }

    #[test]
    fn a_closed_connection_fails() {
        let server = Server::new(drop);
        let (r, took) = local(&server);
        println!("closed: {r:?} after {took:?}");
        assert_eq!(r, Fetched::Failed);
        assert!(took < Duration::from_secs(5), "{took:?}");
        server.join();
    }

    #[test]
    fn a_location_longer_than_the_buffer_is_none() {
        let server = Server::new(|mut s| {
            read_request(&mut s);
            let answer = format!(
                "HTTP/1.1 302 Found\r\nX-Pad: {}\r\nLocation: https://example.invalid/{}\r\nContent-Length: 0\r\n\r\n",
                "p".repeat(20_000),
                "l".repeat(3_000),
            );
            let _ = s.write_all(answer.as_bytes());
            linger(&mut s);
        });
        let (r, took) = local(&server);
        println!(
            "large: status/location {:?} after {took:?}",
            match &r {
                Fetched::Answer { status, location } =>
                    format!("{status} {:?}", location.as_ref().map(String::len)),
                other => format!("{other:?}"),
            }
        );
        assert_eq!(
            r,
            Fetched::Answer {
                status: 302,
                location: None
            }
        );
        server.join();
    }

    /// The limit [`request`] documents: headers trickled one byte a second
    /// keep it blocked past WinHTTP's timeouts. Prints how long; asserts
    /// only that it ends without an answer.
    #[test]
    #[ignore = "slow: measures a trickling server, about a minute"]
    fn a_trickled_answer_outlasts_the_timeouts() {
        let server = Server::new(|mut s| {
            read_request(&mut s);
            let answer = format!("HTTP/1.1 302 Found\r\nX-Slow: {}", "a".repeat(40));
            for b in answer.bytes() {
                if s.write_all(&[b]).is_err() {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
            }
            // Then closes, the headers never ended.
        });
        let (r, took) = local(&server);
        println!("trickle: {r:?} after {took:?}");
        assert!(!matches!(r, Fetched::Answer { .. }), "{r:?}");
        server.join();
    }

    #[test]
    #[ignore = "contacts github.com"]
    fn github_answers_releases_latest_with_a_redirect() {
        let ua = crate::update::user_agent();
        let timed = |path: &str| {
            let start = Instant::now();
            let r = head("github.com", path, &ua);
            (r, start.elapsed())
        };
        let (r, took) = timed("/BurntSushi/ripgrep/releases/latest");
        println!("ripgrep: {r:?} after {took:?}");
        let Fetched::Answer {
            status: 302,
            location: Some(l),
        } = &r
        else {
            panic!("{r:?}")
        };
        assert!(l.starts_with("https://github.com/BurntSushi/ripgrep/releases/tag/"));
        let (r, took) = timed("/example/no-such-repository-here/releases/latest");
        println!("unknown: {r:?} after {took:?}");
        assert!(matches!(r, Fetched::Answer { status: 404, .. }), "{r:?}");
        let (r, took) = timed(&crate::update::latest_path());
        println!("rztray: {r:?} after {took:?}");
        // An address that drops packets: within the timeouts.
        let start = Instant::now();
        let r = head("10.255.255.1", "/", &ua);
        let took = start.elapsed();
        println!("unreachable: {r:?} after {took:?}");
        assert!(matches!(r, Fetched::TimedOut | Fetched::Failed));
        assert!(took < Duration::from_secs(12), "{took:?}");
    }

    // ---- downloads ----------------------------------------------------------------

    use super::download::{self, MAX_REDIRECTS, OPTIONS};
    use crate::update::install::{DownloadError, Downloaded};
    use crate::update::sha256::{digest, hex};
    use crate::update::swap::TempDir;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// A server on 127.0.0.1 that takes any number of connections (each
    /// on a thread of its own) and answers every request on them with
    /// `answer(n, request, stream)`, `n` counting the requests from 0;
    /// `answer` returns whether to keep the connection. Accepting ends
    /// when [`Many::join`] is called or after [`SERVER_WAIT`]; each
    /// connection ends when the client closes it or after [`SERVER_WAIT`]
    /// of silence.
    struct Many {
        port: u16,
        stop: Arc<AtomicBool>,
        requests: Arc<Mutex<Vec<String>>>,
        thread: JoinHandle<()>,
    }

    type Answer = dyn Fn(usize, &str, &mut TcpStream) -> bool + Send + Sync;

    impl Many {
        fn new(
            answer: impl Fn(usize, &str, &mut TcpStream) -> bool + Send + Sync + 'static,
        ) -> Many {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let answer: Arc<Answer> = Arc::new(answer);
            let (stop2, requests2) = (stop.clone(), requests.clone());
            let thread = thread::spawn(move || {
                let start = Instant::now();
                let mut conns = Vec::new();
                while !stop2.load(Ordering::SeqCst) && start.elapsed() < SERVER_WAIT {
                    match listener.accept() {
                        Ok((mut s, _)) => {
                            s.set_nonblocking(false).unwrap();
                            s.set_read_timeout(Some(SERVER_WAIT)).unwrap();
                            s.set_write_timeout(Some(SERVER_WAIT)).unwrap();
                            let (answer, requests) = (answer.clone(), requests2.clone());
                            conns.push(thread::spawn(move || loop {
                                let req = read_request(&mut s);
                                if req.is_empty() {
                                    return;
                                }
                                let n = {
                                    let mut r = requests.lock().unwrap();
                                    r.push(req.clone());
                                    r.len() - 1
                                };
                                if !answer(n, &req, &mut s) {
                                    return;
                                }
                            }));
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
                for c in conns {
                    c.join().unwrap();
                }
            });
            Many {
                port,
                stop,
                requests,
                thread,
            }
        }

        /// Stops accepting, waits for every connection to end (a panic in
        /// one fails the test) and returns the requests received.
        fn join(self) -> Vec<String> {
            self.stop.store(true, Ordering::SeqCst);
            self.thread.join().unwrap();
            let r = self.requests.lock().unwrap().clone();
            r
        }
    }

    fn target(port: u16, path: &str) -> Target<'_> {
        Target {
            scheme: Scheme::Http,
            host: "127.0.0.1",
            port,
            path,
            user_agent: "rztray/test",
        }
    }

    /// Downloads `path` from `server` to `name` in `dir`, at most `max`.
    /// Whatever the failure, the file is not left behind.
    fn fetch(
        server: &Many,
        dir: &TempDir,
        path: &str,
        name: &str,
        max: u64,
    ) -> (Result<Downloaded, DownloadError>, Duration) {
        let start = Instant::now();
        let r = download::get_file(target(server.port, path), &dir.0.join(name), max);
        let r = r.map_err(|f| {
            assert!(f.left.is_empty(), "{f:?}");
            f.error
        });
        (r, start.elapsed())
    }

    /// Some bytes that are not all alike.
    fn body(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 + i / 251) as u8).collect()
    }

    fn ok_head(s: &mut TcpStream, len: Option<usize>) {
        let head = match len {
            Some(n) => format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\n\r\n"),
            None => "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string(),
        };
        let _ = s.write_all(head.as_bytes());
    }

    fn served(len: usize) -> (Vec<u8>, Downloaded) {
        let b = body(len);
        let d = Downloaded {
            bytes: len as u64,
            sha256: digest(&b),
        };
        (b, d)
    }

    #[test]
    fn a_download_with_content_length() {
        let (b, want) = served(200_000);
        let server = Many::new(move |_, _, s| {
            ok_head(s, Some(b.len()));
            let _ = s.write_all(&b);
            true
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(
            &server,
            &dir,
            "/o/r/releases/download/v1.2.3/rztray.exe",
            "rztray.exe.new",
            1 << 20,
        );
        println!("length: {r:?} after {took:?}");
        assert_eq!(r, Ok(want.clone()));
        let on_disk = std::fs::read(dir.0.join("rztray.exe.new")).unwrap();
        assert_eq!(digest(&on_disk), want.sha256);
        let reqs = server.join();
        assert_eq!(reqs.len(), 1);
        assert!(
            reqs[0].starts_with("GET /o/r/releases/download/v1.2.3/rztray.exe HTTP/1.1\r\n"),
            "{}",
            reqs[0]
        );
        assert!(reqs[0].contains("\r\nUser-Agent: rztray/test\r\n"));
        let lower = reqs[0].to_ascii_lowercase();
        assert!(!lower.contains("cookie") && !lower.contains("authorization"));
        // An exact limit is enough.
        let (b, want) = served(1000);
        let server = Many::new(move |_, _, s| {
            ok_head(s, Some(b.len()));
            let _ = s.write_all(&b);
            true
        });
        let (r, _) = fetch(&server, &dir, "/f", "exact", 1000);
        assert_eq!(r, Ok(want));
        server.join();
    }

    #[test]
    fn a_chunked_download() {
        let (b, want) = served(150_001);
        let server = Many::new(move |_, _, s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
            for c in b.chunks(7_777) {
                let _ = s.write_all(format!("{:x}\r\n", c.len()).as_bytes());
                let _ = s.write_all(c);
                let _ = s.write_all(b"\r\n");
            }
            let _ = s.write_all(b"0\r\n\r\n");
            true
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(&server, &dir, "/f", "f", 1 << 20);
        println!("chunked: {r:?} after {took:?}");
        assert_eq!(r, Ok(want));
        server.join();
    }

    #[test]
    fn a_redirect_to_another_server_is_followed_without_cookies() {
        let (b, want) = served(5_000);
        let assets = Many::new(move |_, _, s| {
            ok_head(s, Some(b.len()));
            let _ = s.write_all(&b);
            true
        });
        let to = format!("http://127.0.0.1:{}/blob/abc?sig=1", assets.port);
        let github = Many::new(move |_, _, s| {
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {to}\r\nSet-Cookie: session=secret; Path=/\r\nContent-Length: 0\r\n\r\n"
                )
                .as_bytes(),
            );
            true
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(
            &github,
            &dir,
            "/o/r/releases/download/v1.2.3/f",
            "f",
            1 << 20,
        );
        println!("redirect: {r:?} after {took:?}");
        assert_eq!(r, Ok(want));
        let first = github.join();
        let second = assets.join();
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1, "{second:?}");
        assert!(
            second[0].starts_with("GET /blob/abc?sig=1 HTTP/1.1\r\n"),
            "{}",
            second[0]
        );
        assert!(second[0].contains("\r\nUser-Agent: rztray/test\r\n"));
        let lower = second[0].to_ascii_lowercase();
        assert!(
            !lower.contains("cookie") && !lower.contains("authorization"),
            "{}",
            second[0]
        );
    }

    #[test]
    fn too_many_redirects_fail() {
        let server = Many::new(|n, _, s| {
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: /hop{}\r\nContent-Length: 0\r\n\r\n",
                    n + 1
                )
                .as_bytes(),
            );
            true
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(&server, &dir, "/hop0", "f", 1 << 20);
        let reqs = server.join();
        println!("loop: {r:?} after {took:?}, {} requests", reqs.len());
        assert!(r.is_err(), "{r:?}");
        // The first request and at most MAX_REDIRECTS more.
        assert!(reqs.len() as u32 <= MAX_REDIRECTS + 1, "{}", reqs.len());
        assert!(dir.names().is_empty());
        // As many as allowed is fine.
        let (b, want) = served(10);
        let server = Many::new(move |n, _, s| {
            if (n as u32) < MAX_REDIRECTS {
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: /hop{}\r\nContent-Length: 0\r\n\r\n",
                        n + 1
                    )
                    .as_bytes(),
                );
            } else {
                ok_head(s, Some(b.len()));
                let _ = s.write_all(&b);
            }
            true
        });
        let (r, _) = fetch(&server, &dir, "/hop0", "f", 1 << 20);
        assert_eq!(r, Ok(want));
        assert_eq!(server.join().len() as u32, MAX_REDIRECTS + 1);
    }

    /// A redirect to anywhere but where [`download::get`] may go is the
    /// download's final answer: nothing is asked there. Here the rule is
    /// the tests' (another server on 127.0.0.1 only); the app's rule,
    /// `update::install::redirect`, has its own tests.
    #[test]
    fn a_redirect_elsewhere_is_not_followed() {
        let (b, _) = served(10);
        let other = Many::new(move |_, _, s| {
            ok_head(s, Some(b.len()));
            let _ = s.write_all(&b);
            true
        });
        let port = other.port;
        for (status, to) in [
            (302, format!("http://localhost:{port}/f")),
            (301, format!("https://127.0.0.1:{port}/f")),
            (307, format!("//127.0.0.1:{port}/f")),
            (308, format!("http://127.0.0.1.example.invalid:{port}/f")),
            (303, format!("http://user@127.0.0.1:{port}/f")),
            (302, "f".to_string()),
            (
                302,
                format!("http://127.0.0.1:{port}/{}", "a".repeat(5_000)),
            ),
        ] {
            let github = Many::new(move |_, _, s| {
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 {status} Moved\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"
                    )
                    .as_bytes(),
                );
                // Answered and closed: nothing else is asked on it.
                false
            });
            let dir = TempDir::new("dl");
            let (r, _) = fetch(&github, &dir, "/f", "f", 1 << 20);
            assert_eq!(r, Err(DownloadError::Status(status)));
            assert_eq!(github.join().len(), 1);
            assert!(dir.names().is_empty());
        }
        // A redirect without a Location.
        let github = Many::new(|_, _, s| {
            let _ = s.write_all(b"HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n");
            false
        });
        let dir = TempDir::new("dl");
        let (r, _) = fetch(&github, &dir, "/f", "f", 1 << 20);
        assert_eq!(r, Err(DownloadError::Status(302)));
        github.join();
        assert!(other.join().is_empty());
    }

    /// WinHTTP follows no redirect of a download, as for the check: what
    /// [`OPTIONS`] sets on a request is read back from it.
    #[test]
    fn the_download_options_follow_no_redirect() {
        let get = |o: &[(u32, u32)], option| o.iter().find(|(k, _)| *k == option).map(|(_, v)| *v);
        assert_eq!(
            get(&OPTIONS, WINHTTP_OPTION_REDIRECT_POLICY),
            Some(WINHTTP_OPTION_REDIRECT_POLICY_NEVER)
        );
        let features = get(&OPTIONS, WINHTTP_OPTION_DISABLE_FEATURE).unwrap();
        assert_eq!(
            features,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION
        );
        assert_eq!(
            get(&OPTIONS, WINHTTP_OPTION_AUTOLOGON_POLICY),
            Some(WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH)
        );
        assert_eq!(
            get(&OPTIONS, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT),
            Some(HEADERS_MS)
        );
        // Set on a real https request (not sent), read back.
        let t = Target {
            scheme: Scheme::Https,
            host: "example.invalid",
            port: INTERNET_DEFAULT_HTTPS_PORT,
            path: "/",
            user_agent: "rztray/test",
        };
        let Ok(opened) = open(t, "GET") else {
            panic!("open")
        };
        for (option, value) in OPTIONS {
            assert!(set_u32(&opened.request, option, value), "{option}");
        }
        let v = opened.request.query_u32(WINHTTP_OPTION_REDIRECT_POLICY);
        println!("redirect policy: {v:?}");
        assert_eq!(v, Some(WINHTTP_OPTION_REDIRECT_POLICY_NEVER));
    }

    #[test]
    fn more_than_the_limit_is_refused() {
        // Announced: refused before reading.
        let server = Many::new(|_, _, s| {
            ok_head(s, Some(5_000));
            let _ = s.write_all(&body(5_000));
            true
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(&server, &dir, "/f", "f", 4_999);
        println!("large, announced: {r:?} after {took:?}");
        assert_eq!(r, Err(DownloadError::TooLarge));
        assert!(dir.names().is_empty());
        server.join();
        // Not announced (ends when the connection closes), and chunked.
        let server = Many::new(|_, _, s| {
            ok_head(s, None);
            let _ = s.write_all(&body(300_000));
            false
        });
        let (r, took) = fetch(&server, &dir, "/f", "f", 100_000);
        println!("large, unannounced: {r:?} after {took:?}");
        assert_eq!(r, Err(DownloadError::TooLarge));
        assert!(dir.names().is_empty());
        server.join();
        let server = Many::new(|_, _, s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
            for _ in 0..40 {
                let _ = s.write_all(b"2710\r\n");
                let _ = s.write_all(&body(10_000));
                let _ = s.write_all(b"\r\n");
            }
            let _ = s.write_all(b"0\r\n\r\n");
            true
        });
        let (r, _) = fetch(&server, &dir, "/f", "f", 100_000);
        assert_eq!(r, Err(DownloadError::TooLarge));
        assert!(dir.names().is_empty());
        server.join();
    }

    /// Without a `Content-Length`, ended by the connection or chunked, the
    /// limit is exact: `max` bytes pass, one more fails, and no more than
    /// `max` bytes ever reach the destination.
    #[test]
    fn the_limit_is_exact_without_content_length() {
        const MAX: usize = 100_000;
        for chunked in [false, true] {
            for len in [MAX, MAX + 1] {
                let (b, want) = served(len);
                let server = Many::new(move |_, _, s| {
                    if chunked {
                        let _ =
                            s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
                        for c in b.chunks(7_777) {
                            let _ = s.write_all(format!("{:x}\r\n", c.len()).as_bytes());
                            let _ = s.write_all(c);
                            let _ = s.write_all(b"\r\n");
                        }
                        let _ = s.write_all(b"0\r\n\r\n");
                    } else {
                        ok_head(s, None);
                        let _ = s.write_all(&b);
                    }
                    false
                });
                // Through the sink: what reaches the destination.
                let mut sunk = 0u64;
                let r = download::get(target(server.port, "/f"), MAX as u64, &mut |b| {
                    sunk += b.len() as u64;
                    Ok(())
                });
                println!("chunked {chunked}, {len} bytes: {r:?}, {sunk} handed on");
                assert!(sunk <= MAX as u64, "{sunk}");
                // Into a file.
                let dir = TempDir::new("dl");
                let (f, _) = fetch(&server, &dir, "/f", "f", MAX as u64);
                if len == MAX {
                    assert_eq!(r, Ok(MAX as u64));
                    assert_eq!(f, Ok(want));
                    assert_eq!(std::fs::read(dir.0.join("f")).unwrap().len(), MAX);
                } else {
                    assert_eq!(r, Err(DownloadError::TooLarge));
                    assert_eq!(f, Err(DownloadError::TooLarge));
                    assert!(dir.names().is_empty());
                }
                server.join();
            }
        }
    }

    #[test]
    fn a_short_body_fails_and_leaves_no_file() {
        let server = Many::new(|_, _, s| {
            ok_head(s, Some(100_000));
            let _ = s.write_all(&body(40_000));
            false
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(&server, &dir, "/f", "f", 1 << 20);
        println!("short: {r:?} after {took:?}");
        assert!(
            matches!(r, Err(DownloadError::Short | DownloadError::Network)),
            "{r:?}"
        );
        assert!(dir.names().is_empty());
        server.join();
    }

    /// The file held open elsewhere without delete sharing (an antivirus
    /// scanning it, say) cannot be removed: the failure names it.
    #[test]
    fn a_file_that_cannot_be_removed_is_named() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        let dir = TempDir::new("dl");
        let dest = dir.0.join("rztray.exe.new");
        let held: Arc<Mutex<Option<std::fs::File>>> = Arc::default();
        let (dest2, held2) = (dest.clone(), held.clone());
        let server = Many::new(move |_, _, s| {
            // The file is made before the request is sent.
            let f = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(&dest2)
                .unwrap();
            *held2.lock().unwrap() = Some(f);
            ok_head(s, Some(100_000));
            let _ = s.write_all(&body(40_000));
            false
        });
        let r = download::get_file(target(server.port, "/f"), &dest, 1 << 20);
        println!("held open: {r:?}");
        let f = r.unwrap_err();
        assert!(
            matches!(f.error, DownloadError::Short | DownloadError::Network),
            "{f:?}"
        );
        assert_eq!(f.left, vec![dest.clone()]);
        assert!(dest.exists());
        drop(held.lock().unwrap().take());
        server.join();
        // Once let go, it can be removed.
        std::fs::remove_file(&dest).unwrap();
    }

    #[test]
    fn a_server_that_stops_half_way_leaves_no_file() {
        let server = Many::new(|_, _, s| {
            ok_head(s, Some(100_000));
            let _ = s.write_all(&body(40_000));
            until_closed(s);
            false
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(&server, &dir, "/f", "f", 1 << 20);
        println!("stalled: {r:?} after {took:?}");
        assert!(
            matches!(r, Err(DownloadError::TimedOut | DownloadError::Network)),
            "{r:?}"
        );
        // A read's timeout (about 4 s measured alone, 7 s with the other
        // tests running) and some slack.
        assert!(took < Duration::from_secs(10), "{took:?}");
        assert!(dir.names().is_empty());
        server.join();
    }

    #[test]
    fn not_found_and_other_statuses() {
        let server = Many::new(|n, _, s| {
            let status = if n == 0 { "404 Not Found" } else { "500 Oops" };
            let _ = s.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Length: 9\r\n\r\nnot found").as_bytes(),
            );
            true
        });
        let dir = TempDir::new("dl");
        let (r, _) = fetch(&server, &dir, "/f", "f", 1 << 20);
        println!("404: {r:?}");
        assert_eq!(r, Err(DownloadError::NotFound));
        let (r, _) = fetch(&server, &dir, "/f", "f", 1 << 20);
        assert_eq!(r, Err(DownloadError::Status(500)));
        assert!(dir.names().is_empty());
        server.join();
    }

    #[test]
    fn a_silent_server_times_out_and_leaves_no_file() {
        let server = Many::new(|_, _, s| {
            until_closed(s);
            false
        });
        let dir = TempDir::new("dl");
        let (r, took) = fetch(&server, &dir, "/f", "f", 1 << 20);
        println!("silent: {r:?} after {took:?}");
        assert!(
            matches!(r, Err(DownloadError::TimedOut | DownloadError::Network)),
            "{r:?}"
        );
        // The headers' timeout, 5 s, and slack for a loaded machine.
        assert!(took < Duration::from_secs(10), "{took:?}");
        assert!(dir.names().is_empty());
        server.join();
    }

    #[test]
    fn an_existing_destination_is_left_alone() {
        let server = Many::new(|_, _, s| {
            ok_head(s, Some(3));
            let _ = s.write_all(b"new");
            true
        });
        let dir = TempDir::new("dl");
        dir.write("rztray.exe.new", "keep");
        let (r, _) = fetch(&server, &dir, "/f", "rztray.exe.new", 1 << 20);
        println!("exists: {r:?}");
        assert_eq!(r, Err(DownloadError::File(ErrorKind::AlreadyExists)));
        assert_eq!(dir.read("rztray.exe.new").as_deref(), Some("keep"));
        // Nothing was asked.
        assert!(server.join().is_empty());
    }

    /// The real chain: github.com redirects to its asset host. ripgrep
    /// 14.1.1's Windows zip (about 2 MB) against the digest in its
    /// `.sha256` asset.
    #[test]
    #[ignore = "contacts github.com"]
    fn github_serves_a_release_asset_through_its_redirect() {
        let ua = crate::update::user_agent();
        let base = "/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-pc-windows-msvc.zip";
        let start = Instant::now();
        let sums = download::download_bytes("github.com", &format!("{base}.sha256"), &ua, 4096);
        println!(
            "sum file: {:?} after {:?}",
            sums.as_ref()
                .map(|b| String::from_utf8_lossy(b).into_owned()),
            start.elapsed()
        );
        let sums = String::from_utf8(sums.unwrap()).unwrap();
        let want = sums
            .split_whitespace()
            .find(|w| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap()
            .to_ascii_lowercase();
        let dir = TempDir::new("live");
        let start = Instant::now();
        let r = download::download("github.com", base, &ua, &dir.0.join("rg.zip"), 32 << 20);
        println!("zip: {r:?} after {:?}", start.elapsed());
        let r = r.unwrap();
        assert_eq!(hex(&r.sha256), want);
        assert_eq!(
            r.bytes,
            std::fs::metadata(dir.0.join("rg.zip")).unwrap().len()
        );
        // A file the release does not have.
        let r = download::download_bytes("github.com", &format!("{base}.nope"), &ua, 4096);
        println!("missing: {r:?}");
        assert_eq!(r, Err(DownloadError::NotFound));
    }

    // ---- a release's downloader ----------------------------------------------------

    use super::Release;
    use crate::update::install::{asset_path, install, Asset, Downloader, Failed, Failure};
    use crate::update::swap::{clean, RealFs};
    use crate::update::{parse_version, Version};
    use std::collections::HashMap;

    fn release_v() -> Version {
        parse_version("1.2.3").unwrap()
    }

    /// A release directory on a local server: `SHA256SUMS` for `exes`,
    /// the exes (`served` may differ from what the sums say), at their
    /// paths for [`release_v`]; anything else is 404.
    fn release_server(exes: &[(Asset, &str)], served: &[(Asset, &str)], sums: bool) -> Many {
        let v = release_v();
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        let mut text = String::new();
        for &(a, body) in exes {
            text.push_str(&format!(
                "{}  {}\n",
                hex(&digest(body.as_bytes())),
                a.name()
            ));
        }
        if sums {
            files.insert(asset_path(&v, Asset::Sums), text.into_bytes());
        }
        for &(a, body) in served {
            files.insert(asset_path(&v, a), body.as_bytes().to_vec());
        }
        Many::new(move |_, req, s| {
            let path = req.split(' ').nth(1).unwrap_or("");
            match files.get(path) {
                Some(b) => {
                    ok_head(s, Some(b.len()));
                    let _ = s.write_all(b);
                }
                None => {
                    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                }
            }
            true
        })
    }

    /// A folder as installed: the stand-ins of rztray and rzctl.
    fn installed_dir() -> TempDir {
        let d = TempDir::new("release");
        d.write("rztray.exe", "tray 1");
        d.write("rzctl.exe", "ctl 1");
        d
    }

    fn as_installed(d: &TempDir) {
        assert_eq!(d.names(), ["rzctl.exe", "rztray.exe"]);
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 1"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 1"));
    }

    /// The whole install over HTTP: the sums, then both exes, swapped in;
    /// then the next start's clean-up.
    #[test]
    fn a_release_installs_from_a_server() {
        let both = [(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")];
        let server = release_server(&both, &both, true);
        let d = installed_dir();
        let v = release_v();
        let start = Instant::now();
        let r = install(&v, &d.0, &mut Release::local(&v, server.port), &mut RealFs);
        println!("install: {r:?} after {:?}", start.elapsed());
        assert_eq!(r, Ok(vec![Asset::Rztray, Asset::Rzctl]));
        assert_eq!(
            d.names(),
            ["rzctl.exe", "rzctl.exe.old", "rztray.exe", "rztray.exe.old"]
        );
        assert_eq!(d.read("rztray.exe").as_deref(), Some("tray 2"));
        assert_eq!(d.read("rzctl.exe").as_deref(), Some("ctl 2"));
        assert_eq!(d.read("rztray.exe.old").as_deref(), Some("tray 1"));
        let reqs = server.join();
        let lines: Vec<&str> = reqs.iter().map(|r| r.lines().next().unwrap()).collect();
        assert_eq!(
            lines,
            [
                "GET /Couiz/rztray/releases/download/v1.2.3/SHA256SUMS HTTP/1.1",
                "GET /Couiz/rztray/releases/download/v1.2.3/rztray.exe HTTP/1.1",
                "GET /Couiz/rztray/releases/download/v1.2.3/rzctl.exe HTTP/1.1",
            ]
        );
        for r in &reqs {
            assert!(r.contains(&format!(
                "\r\nUser-Agent: {}\r\n",
                crate::update::user_agent()
            )));
        }
        // The next start: the `.old` files go, nothing else.
        let c = clean(&mut RealFs, &d.0);
        assert_eq!(c.removed, ["rztray.exe.old", "rzctl.exe.old"]);
        assert_eq!(d.names(), ["rzctl.exe", "rztray.exe"]);
    }

    #[test]
    fn a_wrong_digest_or_a_missing_asset_leaves_the_folder_as_it_was() {
        let v = release_v();
        let both = [(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl 2")];
        // rzctl.exe is not the one the sums name.
        let server = release_server(
            &both,
            &[(Asset::Rztray, "tray 2"), (Asset::Rzctl, "ctl X")],
            true,
        );
        let d = installed_dir();
        let r = install(&v, &d.0, &mut Release::local(&v, server.port), &mut RealFs);
        println!("mismatch: {r:?}");
        assert_eq!(r, Err(Failure::Mismatch(Asset::Rzctl).into()));
        as_installed(&d);
        server.join();
        // rztray.exe missing from the release.
        let server = release_server(&both, &[(Asset::Rzctl, "ctl 2")], true);
        let r = install(&v, &d.0, &mut Release::local(&v, server.port), &mut RealFs);
        println!("missing exe: {r:?}");
        assert_eq!(
            r,
            Err(Failure::Download(Asset::Rztray, DownloadError::NotFound).into())
        );
        as_installed(&d);
        server.join();
        // No sums: nothing else is asked for.
        let server = release_server(&both, &both, false);
        let r = install(&v, &d.0, &mut Release::local(&v, server.port), &mut RealFs);
        println!("missing sums: {r:?}");
        assert_eq!(
            r,
            Err(Failure::Download(Asset::Sums, DownloadError::NotFound).into())
        );
        as_installed(&d);
        assert_eq!(server.join().len(), 1);
    }

    /// The downloader fetches the assets of its release and nothing else,
    /// within each asset's own limit; outside the tests it can only be
    /// made for github.com over HTTPS.
    #[test]
    fn the_release_downloader_asks_for_nothing_else() {
        let v = release_v();
        let real = Release::new(&v);
        assert!(matches!(real.scheme, Scheme::Https));
        assert_eq!(
            (real.host, real.port),
            ("github.com", INTERNET_DEFAULT_HTTPS_PORT)
        );
        let server = Many::new(|_, _, s| {
            ok_head(s, Some(2));
            let _ = s.write_all(b"ok");
            true
        });
        let mut d = Release::local(&v, server.port);
        let dir = TempDir::new("release");
        for path in [
            "/Couiz/rztray/releases/download/v1.2.4/rztray.exe",
            "/Couiz/rztray/releases/download/v1.2.3/other.exe",
            "/Couiz/rztray/releases/download/v1.2.3/rztray.exe/../x",
            "/Couiz/rztray/releases/download/v1.2.3/RZTRAY.EXE",
            "/someone/rztray/releases/download/v1.2.3/rztray.exe",
            "https://evil.example/Couiz/rztray/releases/download/v1.2.3/rztray.exe",
            "//evil.example/Couiz/rztray/releases/download/v1.2.3/rztray.exe",
            "",
            "/",
        ] {
            assert_eq!(
                d.bytes(path, 1 << 20),
                Err(DownloadError::Refused),
                "{path}"
            );
            let r = d.file(path, &dir.0.join("f"), 1 << 20);
            assert_eq!(
                r,
                Err(Failed {
                    error: DownloadError::Refused,
                    left: vec![]
                }),
                "{path}"
            );
        }
        assert!(dir.names().is_empty());
        assert!(server.join().is_empty(), "a refused path was requested");
        // Each asset's own limit holds whatever the caller asks.
        let big = vec![b'0'; crate::update::sums::MAX_SUMS + 1];
        let server = Many::new(move |_, _, s| {
            ok_head(s, Some(big.len()));
            let _ = s.write_all(&big);
            true
        });
        let mut d = Release::local(&v, server.port);
        let r = d.bytes(&asset_path(&v, Asset::Sums), u64::MAX);
        assert_eq!(r, Err(DownloadError::TooLarge));
        server.join();
    }
}
