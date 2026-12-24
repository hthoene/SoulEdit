//! Fetches files from the web and sends them there. Only the native build has this crate; what may
//! be asked for at all is decided in `souledit_commands::web`.
//!
//! Whoever types an address must not reach what only the server can reach. So the name is resolved
//! by `Checked`, which refuses a name with any address that is not public, and the connection goes
//! to one of the addresses it has looked at: nobody resolves the name a second time. A redirect is a
//! new request and passes the same check.

#![forbid(unsafe_code)]

mod resolver;
#[cfg(test)]
mod tests;

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, ErrorKind, Read as _, Seek as _, Write as _};
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::crypto::{CryptoProvider, ring};
use souledit_commands::web::{Address, Bounds, Upload, Web, WebError, harmless, is_public};
use ureq::config::Config;
use ureq::http::{HeaderMap, Response, header};
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};
use ureq::unversioned::resolver::{DefaultResolver, Resolver};
use ureq::unversioned::transport::{Connector as _, RustlsConnector, TcpConnector};
use ureq::{Agent, Body, Error, Timeout};

use resolver::Checked;

/// How often a server may send us on to another of its files.
const REDIRECTS: u32 = 5;
/// The longest that finding the addresses of a name takes.
const RESOLVING: Duration = Duration::from_secs(10);
/// The longest that a connection takes until it is safe.
const CONNECTING: Duration = Duration::from_secs(15);
/// The most bytes of the header of an answer.
const MOST_HEADER: usize = 16 << 10;
/// The most bytes of the answer to a file we send.
const MOST_ANSWER: u64 = 2 << 10;
/// How much is read at once.
const PIECE: usize = 32 << 10;

/// Who talks to the web in this build. `log` gets what is for the operator alone: why a server
/// cannot be reached.
#[allow(
    clippy::unnecessary_wraps,
    reason = "souledit-no-web has the same function"
)]
pub fn web(log: fn(&str)) -> Option<Arc<dyn Web>> {
    Some(Arc::new(Client {
        log,
        resolver: Arc::new(DefaultResolver::default()),
        is_public,
    }))
}

/// The cryptography of ring, which builds for every system we have without tools of its own.
#[allow(
    deprecated,
    reason = "it lacks key exchange that withstands quantum computers, which files for everybody \
              do not need; what has it brings a large build in C along"
)]
fn provider() -> CryptoProvider {
    ring::default_provider()
}

/// The authorities the system trusts.
#[cfg(not(target_os = "macos"))]
fn of_the_system() -> Vec<Certificate<'static>> {
    let all = rustls_native_certs::load_native_certs().certs;
    let all = all.iter().map(|one| Certificate::from_der(one).to_owned());
    all.collect()
}

/// The same from the file macOS has for programs that do not ask its keychain, which takes
/// Apple's own SDK to build.
#[cfg(target_os = "macos")]
fn of_the_system() -> Vec<Certificate<'static>> {
    in_file(Path::new("/etc/ssl/cert.pem")).unwrap_or_default()
}

/// The certificates of a PEM file.
fn in_file(path: &Path) -> io::Result<Vec<Certificate<'static>>> {
    let text = std::fs::read(path)?;
    let items = parse_pem(&text).filter_map(Result::ok);
    let all = items.filter_map(|item| match item {
        PemItem::Certificate(one) => Some(one),
        _ => None,
    });
    Ok(all.collect())
}

/// Holds nothing between two transfers: no connection, no certificate.
#[derive(Debug)]
struct Client {
    log: fn(&str),
    resolver: Arc<dyn Resolver>,
    is_public: fn(IpAddr) -> bool,
}

/// One transfer, with all its redirects.
struct Transfer<'a> {
    agent: Agent,
    bounds: &'a Bounds,
    end: Instant,
}

impl Web for Client {
    fn fetch(
        &self,
        from: &Address,
        bounds: &Bounds,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), WebError> {
        let result = self
            .begin(from, bounds)
            .and_then(|transfer| transfer.fetch(from, into, each));
        self.told(from, bounds, result)
    }

    fn send(&self, to: &Address, bounds: &Bounds, what: Upload) -> Result<String, WebError> {
        let result = self
            .begin(to, bounds)
            .and_then(|transfer| transfer.send(to, what));
        self.told(to, bounds, result)
    }
}

/// Why a transfer failed, with what only the operator may know.
struct Fault {
    told: WebError,
    /// For the log.
    why: Option<String>,
}

impl From<WebError> for Fault {
    fn from(told: WebError) -> Self {
        Self { told, why: None }
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let told = kind(&error);
        let is_told = matches!(told, WebError::TimedOut);
        Self {
            told,
            why: (!is_told).then(|| error.to_string()),
        }
    }
}

/// What a player may know of an error.
fn kind(error: &Error) -> WebError {
    match error {
        // These two have times of their own, shorter than the one the player is told.
        Error::Timeout(Timeout::Resolve | Timeout::Connect) => WebError::Unreachable,
        Error::Timeout(_) => WebError::TimedOut,
        Error::Rustls(error) => tls(error),
        Error::Io(error) => match error.get_ref().and_then(|error| error.downcast_ref()) {
            Some(error) => tls(error),
            None => match error.kind() {
                ErrorKind::UnexpectedEof
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::InvalidData => WebError::Cut,
                _ => WebError::Unreachable,
            },
        },
        Error::Http(_)
        | Error::Protocol(_)
        | Error::LargeResponseHeader(..)
        | Error::BodyStalled => WebError::Cut,
        _ => WebError::Unreachable,
    }
}

fn tls(error: &rustls::Error) -> WebError {
    match error {
        rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented => {
            WebError::Certificate
        }
        _ => WebError::Unreachable,
    }
}

impl Client {
    /// Gets everything ready for the first request, without one.
    fn begin<'a>(&self, server: &Address, bounds: &'a Bounds) -> Result<Transfer<'a>, Fault> {
        let end = Instant::now() + bounds.time;
        let trusted = self.trusted(server, bounds.certificates.as_deref());
        if trusted.is_empty() {
            return Err(Fault {
                told: WebError::Unreachable,
                why: Some("the system has no certificates to check it with".to_owned()),
            });
        }
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::from(trusted))
            .unversioned_rustls_crypto_provider(Arc::new(provider()))
            .build();
        let config = Config::builder()
            .https_only(true)
            // A proxy would resolve the name again, out of our sight.
            .proxy(None)
            // We follow them ourselves.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .max_response_header_size(MOST_HEADER)
            .max_idle_connections(0)
            .timeout_resolve(Some(RESOLVING))
            .timeout_connect(Some(CONNECTING))
            .user_agent("SoulEdit")
            // What is unpacked on the way would escape the bound for the size.
            .accept_encoding("identity")
            .tls_config(tls)
            .build();
        let connector = ().chain(TcpConnector::default()).chain(RustlsConnector::default());
        let resolver = Checked {
            inner: Arc::clone(&self.resolver),
            is_public: self.is_public,
        };
        let agent = Agent::with_parts(config, connector, resolver);
        let ended = agent.clone();
        bounds.stop.wake_with(move || ended.shutdown());
        Ok(Transfer { agent, bounds, end })
    }

    /// The certificates of the authorities that the system and the operator trust.
    fn trusted(&self, server: &Address, more: Option<&Path>) -> Vec<Certificate<'static>> {
        let mut all = of_the_system();
        if let Some(path) = more {
            match in_file(path) {
                Ok(own) => all.extend(own),
                Err(e) => self.log(server, &format!("{} cannot be read: {e}", path.display())),
            }
        }
        all
    }

    /// Never names the path, which may hold a secret.
    fn log(&self, server: &Address, why: &str) {
        (self.log)(&format!("{} on the web: {why}", server.host()));
    }

    /// Keeps to itself what the player is not to know.
    fn told<T>(
        &self,
        server: &Address,
        bounds: &Bounds,
        result: Result<T, Fault>,
    ) -> Result<T, WebError> {
        // An end from outside can look like any other, even like the end of the file.
        if bounds.stop.is_stopped() {
            return Err(WebError::Stopped);
        }
        result.map_err(|fault| {
            if let Some(why) = fault.why {
                // Certificates and answers have texts of others in them.
                self.log(server, &harmless(&why));
            }
            fault.told
        })
    }
}

impl Transfer<'_> {
    /// The time that is left, for one request.
    fn left(&self) -> Result<Duration, WebError> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(WebError::TimedOut);
        }
        Ok(left)
    }

    fn fetch(
        &self,
        from: &Address,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), Fault> {
        let mut from = from.clone();
        for _ in 0..=REDIRECTS {
            let request = self.agent.get(from.to_string());
            let request = request.config().timeout_global(Some(self.left()?)).build();
            let answer = request.call()?;
            if answer.status().is_redirection() {
                let to = answer.headers().get(header::LOCATION);
                let to = to.and_then(|to| from.redirected(to.to_str().ok()?));
                from = to.ok_or(WebError::Redirect)?;
                continue;
            }
            return self.save(answer, into, each);
        }
        Err(WebError::Redirect.into())
    }

    fn save(
        &self,
        answer: Response<Body>,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), Fault> {
        if answer.status() != 200 {
            return Err(WebError::Status(answer.status().as_u16()).into());
        }
        check_packing(answer.headers())?;
        let most = self.bounds.bytes;
        let named = answer.body().content_length();
        if named.is_some_and(|bytes| bytes > most) {
            return Err(WebError::TooLarge.into());
        }
        let mut from = answer.into_body().into_reader();
        let mut piece = vec![0; PIECE];
        let mut bytes = 0;
        loop {
            let read = match from.read(&mut piece) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(Error::from(error).into()),
            };
            bytes += read as u64;
            if bytes > most {
                return Err(WebError::TooLarge.into());
            }
            into.write_all(&piece[..read]).map_err(WebError::Disk)?;
            each(bytes);
            self.left()?;
        }
        if named.is_some_and(|named| named != bytes) {
            return Err(WebError::Cut.into());
        }
        Ok(())
    }

    fn send(&self, to: &Address, what: Upload) -> Result<String, Fault> {
        let mut file = what.file;
        file.rewind().map_err(WebError::Disk)?;
        let request = self
            .agent
            .post(to.to_string())
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header("SoulEdit-Name", encoded(&what.name))
            .header("SoulEdit-Format", what.format);
        let request = request.config().timeout_global(Some(self.left()?)).build();
        let answer = request.send(file)?;
        if !matches!(answer.status().as_u16(), 200 | 201) {
            return Err(WebError::Status(answer.status().as_u16()).into());
        }
        check_packing(answer.headers())?;
        let mut text = String::new();
        let body = answer.into_body().into_reader();
        let read = body.take(MOST_ANSWER + 1).read_to_string(&mut text);
        read.map_err(Error::from)?;
        if text.len() as u64 > MOST_ANSWER {
            return Err(WebError::Cut.into());
        }
        Ok(text)
    }
}

/// Nothing is unpacked here, so nothing packed is taken: we have asked for none.
fn check_packing(headers: &HeaderMap) -> Result<(), WebError> {
    let packing = headers.get(header::CONTENT_ENCODING);
    match packing {
        Some(packing) if !packing.as_bytes().eq_ignore_ascii_case(b"identity") => {
            Err(WebError::Cut)
        }
        _ => Ok(()),
    }
}

/// A name as it can stand in a header: everything but letters, digits, `-`, `_` and `.` as `%` and
/// the number of the byte.
fn encoded(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.".contains(&byte) {
            text.push(char::from(byte));
        } else {
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}
