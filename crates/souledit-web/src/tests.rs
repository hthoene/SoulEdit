//! Against a server here that misbehaves in every way we know of. It has the address 127.0.0.2,
//! which counts as public here; 127.0.0.1 stands for everything that is not.

use std::cell::RefCell;
use std::io::{BufRead as _, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::thread;

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, date_time_ymd};
use rustls::pki_types::PrivateKeyDer;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use souledit_commands::web::Stop;
use ureq::http::Uri;
use ureq::unversioned::resolver::ResolvedSocketAddrs;
use ureq::unversioned::transport::NextTimeout;

use super::*;

const OPEN: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
const SHUT: Ipv4Addr = Ipv4Addr::LOCALHOST;

thread_local! {
    /// What the operator is told.
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Answers the addresses of its list one after the other, the last one for ever.
#[derive(Debug)]
struct Names(Vec<Vec<IpAddr>>, AtomicUsize);

impl Resolver for Names {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let turn = self.1.fetch_add(1, SeqCst).min(self.0.len() - 1);
        let mut found = self.empty();
        for ip in &self.0[turn] {
            found.push(SocketAddr::new(*ip, uri.port_u16().unwrap()));
        }
        Ok(found)
    }
}

type Stream = StreamOwned<ServerConnection, TcpStream>;

/// An authority that nobody but these tests knows.
struct Authority {
    issuer: Issuer<'static, KeyPair>,
    /// Its certificate.
    file: PathBuf,
}

impl Authority {
    fn new(name: &str) -> Self {
        let key = KeyPair::generate().unwrap();
        let mut about = CertificateParams::default();
        about.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let text = about.self_signed(&key).unwrap().pem();
        let file = std::env::temp_dir().join(format!("souledit-{}-{name}.pem", std::process::id()));
        std::fs::write(&file, text).unwrap();
        let issuer = Issuer::new(about, key);
        Self { issuer, file }
    }

    fn proves(&self, name: &str, until: i32) -> ServerConfig {
        let key = KeyPair::generate().unwrap();
        let mut about = CertificateParams::new([name.to_owned()]).unwrap();
        about.not_after = date_time_ymd(until, 1, 1);
        let own = about.signed_by(&key, &self.issuer).unwrap();
        let key = PrivateKeyDer::try_from(key.serialize_der()).unwrap();
        ServerConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![own.der().clone()], key)
            .unwrap()
    }
}

/// A server that answers every request with what `answer` does.
struct Server {
    authority: Authority,
    port: u16,
}

impl Server {
    fn new(name: &str, answer: impl Fn(&str, &mut Stream) + Send + Sync + 'static) -> Self {
        Self::proving(name, "files.example.com", 2100, answer)
    }

    fn proving(
        test: &str,
        name: &str,
        until: i32,
        answer: impl Fn(&str, &mut Stream) + Send + Sync + 'static,
    ) -> Self {
        let authority = Authority::new(test);
        let config = Arc::new(authority.proves(name, until));
        let listener = TcpListener::bind((OPEN, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let answer = Arc::new(answer);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (config, answer) = (Arc::clone(&config), Arc::clone(&answer));
                thread::spawn(move || {
                    let connection = ServerConnection::new(config).unwrap();
                    let mut stream = StreamOwned::new(connection, stream.unwrap());
                    let mut request = String::new();
                    let mut lines = BufReader::with_capacity(1, &mut stream);
                    // A client that does not trust us ends it here.
                    while lines.read_line(&mut request).is_ok_and(|read| read > 2) {}
                    if request.ends_with("\r\n\r\n") {
                        answer(&request, &mut stream);
                        stream.conn.send_close_notify();
                        let _ = stream.flush();
                    }
                });
            }
        });
        Self { authority, port }
    }

    fn address(&self, path: &str) -> Address {
        Address::parse(&format!("https://files.example.com:{}{path}", self.port)).unwrap()
    }

    fn bounds(&self) -> Bounds {
        Bounds {
            bytes: 1 << 20,
            time: Duration::from_secs(20),
            certificates: Some(self.authority.file.clone()),
            stop: Arc::default(),
        }
    }

    fn fetch(&self, path: &str) -> Result<Vec<u8>, WebError> {
        fetch(&names(&[&[OPEN]]), &self.address(path), &self.bounds())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.authority.file);
    }
}

fn client(resolver: Names, is_public: fn(IpAddr) -> bool) -> Client {
    Client {
        log: |line| LOG.with_borrow_mut(|log| log.push(line.to_owned())),
        resolver: Arc::new(resolver),
        is_public,
    }
}

/// The addresses a name has, each time somebody asks.
fn names(turns: &[&[Ipv4Addr]]) -> Client {
    let turns = turns
        .iter()
        .map(|turn| turn.iter().map(|&ip| ip.into()).collect());
    client(Names(turns.collect(), AtomicUsize::new(0)), |ip| ip == OPEN)
}

/// A file without a name.
fn blank(near: &Path) -> File {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = near.with_extension(NEXT.fetch_add(1, SeqCst).to_string());
    let mut options = File::options();
    let file = options.read(true).write(true).create_new(true).open(&path);
    std::fs::remove_file(path).unwrap();
    file.unwrap()
}

fn fetch(client: &Client, from: &Address, bounds: &Bounds) -> Result<Vec<u8>, WebError> {
    let mut file = blank(bounds.certificates.as_deref().unwrap());
    let mut last = 0;
    client.fetch(from, bounds, &mut file, &mut |bytes| last = bytes)?;
    file.rewind().unwrap();
    let mut all = Vec::new();
    file.read_to_end(&mut all).unwrap();
    assert_eq!(last, all.len() as u64);
    Ok(all)
}

/// Counts who comes to where nobody may be sent.
fn shut(port: u16) -> Arc<AtomicUsize> {
    let listener = TcpListener::bind((SHUT, port)).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    thread::spawn(move || {
        for _ in listener.incoming() {
            seen.fetch_add(1, SeqCst);
        }
    });
    count
}

fn say(stream: &mut Stream, text: &str) {
    // Whoever has heard enough hangs up.
    let _ = stream.write_all(text.as_bytes());
}

#[test]
fn a_file_comes_as_it_is_and_nobody_learns_who_asks() {
    let server = Server::new("whole", |request, stream| {
        assert!(
            request.starts_with("GET /a/b?c=1 HTTP/1.1\r\n"),
            "{request}"
        );
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("\r\nuser-agent: souledit\r\n"), "{request}");
        assert!(lower.contains("\r\nhost: files.example.com:"), "{request}");
        assert!(
            lower.contains("\r\naccept-encoding: identity\r\n"),
            "{request}"
        );
        say(stream, "HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n");
        say(stream, &"x".repeat(100_000));
    });
    assert_eq!(server.fetch("/a/b?c=1").unwrap(), vec![b'x'; 100_000]);
}

#[test]
fn redirects_stay_on_the_server() {
    let server = Server::new("redirects", |request, stream| {
        let path = request.split(' ').nth(1).unwrap();
        let port = stream.sock.local_addr().unwrap().port();
        let to = match path {
            "/moved" => "file".to_owned(),
            "/other" => format!("https://other.example.com:{port}/file"),
            "/local" => format!("https://127.0.0.1:{port}/file"),
            "/plain" => "http://files.example.com/file".to_owned(),
            "/port" => format!("https://files.example.com:{}/file", port ^ 1),
            "/circle" => "/circle".to_owned(),
            "/none" => return say(stream, "HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n"),
            _ => return say(stream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi"),
        };
        say(
            stream,
            &format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"),
        );
    });
    let strangers = shut(server.port);
    assert_eq!(server.fetch("/moved").unwrap(), b"hi");
    for bad in ["/other", "/local", "/plain", "/port", "/circle", "/none"] {
        let result = server.fetch(bad);
        assert!(
            matches!(result, Err(WebError::Redirect)),
            "{bad}: {result:?}"
        );
    }

    // The name leads elsewhere once we come back.
    let client = names(&[&[OPEN], &[SHUT]]);
    let result = fetch(&client, &server.address("/moved"), &server.bounds());
    assert!(matches!(result, Err(WebError::Unreachable)), "{result:?}");
    assert_eq!(strangers.load(SeqCst), 0);
}

#[test]
fn a_name_that_leads_inside_is_not_asked() {
    let server = Server::new("inside", |_, stream| {
        say(stream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi");
    });
    let strangers = shut(server.port);
    let from = server.address("/secret");
    for turn in [&[SHUT][..], &[OPEN, SHUT], &[SHUT, OPEN]] {
        let result = fetch(&names(&[turn]), &from, &server.bounds());
        assert!(matches!(result, Err(WebError::Unreachable)), "{result:?}");
    }
    let log = LOG.take();
    assert_eq!(log.len(), 3);
    for line in &log {
        assert!(
            line.contains("files.example.com") && line.contains("127.0.0.1"),
            "{line}"
        );
        assert!(!line.contains("secret"), "{line}");
    }

    // As the plugin has it, IPv4 written as IPv6 included.
    for inside in [
        "127.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "10.0.0.1",
        "fe80::1",
    ] {
        let names = Names(vec![vec![inside.parse().unwrap()]], AtomicUsize::new(0));
        let result = fetch(&client(names, is_public), &from, &server.bounds());
        assert!(matches!(result, Err(WebError::Unreachable)), "{result:?}");
    }
    assert_eq!(strangers.load(SeqCst), 0);
}

#[test]
fn size_and_time_have_an_end() {
    let server = Server::new("ends", |request, stream| {
        match request.split(' ').nth(1).unwrap() {
            "/named" => say(stream, "HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n"),
            "/endless" => {
                say(stream, "HTTP/1.1 200 OK\r\n\r\n");
                while stream.write_all(&[0; 4096]).is_ok() {}
            }
            "/slow" => {
                say(stream, "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
                while stream.write_all(&[0]).and_then(|()| stream.flush()).is_ok() {
                    thread::sleep(Duration::from_millis(50));
                }
            }
            "/slow-header" => {
                say(stream, "HTTP/1.1 200 OK\r\nA: ");
                while stream.write_all(b"a").and_then(|()| stream.flush()).is_ok() {
                    thread::sleep(Duration::from_millis(50));
                }
            }
            _ => thread::sleep(Duration::from_secs(5)),
        }
    });
    for large in ["/named", "/endless"] {
        let result = server.fetch(large);
        assert!(
            matches!(result, Err(WebError::TooLarge)),
            "{large}: {result:?}"
        );
    }
    thread::scope(|scope| {
        for slow in ["/slow", "/slow-header", "/silent"] {
            let server = &server;
            scope.spawn(move || {
                let bounds = Bounds {
                    time: Duration::from_millis(700),
                    ..server.bounds()
                };
                let start = Instant::now();
                let result = fetch(&names(&[&[OPEN]]), &server.address(slow), &bounds);
                assert!(
                    matches!(result, Err(WebError::TimedOut)),
                    "{slow}: {result:?}"
                );
                assert!(start.elapsed() < Duration::from_secs(4), "{slow}");
            });
        }
    });
}

#[test]
fn an_answer_that_is_none_is_no_file() {
    let server = Server::new("answers", |request, stream| {
        match request.split(' ').nth(1).unwrap() {
            "/short" => say(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort",
            ),
            "/chunks" => say(
                stream,
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nshort\r\n",
            ),
            "/length" => say(stream, "HTTP/1.1 200 OK\r\nContent-Length: x\r\n\r\nshort"),
            "/packed" => say(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 5\r\n\r\nshort",
            ),
            "/header" => say(
                stream,
                &format!("HTTP/1.1 200 OK\r\nA: {}\r\n\r\n", "a".repeat(100_000)),
            ),
            "/noise" => say(stream, "SSH-2.0-OpenSSH\r\n\r\n"),
            "/nothing" => {}
            _ => say(
                stream,
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
            ),
        }
    });
    for bad in [
        "/short", "/chunks", "/length", "/packed", "/header", "/noise", "/nothing",
    ] {
        let result = server.fetch(bad);
        assert!(matches!(result, Err(WebError::Cut)), "{bad}: {result:?}");
    }
    let result = server.fetch("/gone");
    assert!(matches!(result, Err(WebError::Status(404))), "{result:?}");
}

#[test]
fn a_server_has_to_prove_its_name() {
    let answer = |_: &str, stream: &mut Stream| {
        say(stream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi");
    };
    let other = Server::proving("other-name", "other.example.com", 2100, answer);
    let old = Server::proving("old", "files.example.com", 2020, answer);
    for server in [&other, &old] {
        let result = server.fetch("/");
        assert!(matches!(result, Err(WebError::Certificate)), "{result:?}");
    }
    // One that is right, by an authority that nobody has told us of.
    let right = Server::new("right", answer);
    let bounds = Bounds {
        certificates: Some(old.authority.file.clone()),
        ..right.bounds()
    };
    let result = fetch(&names(&[&[OPEN]]), &right.address("/"), &bounds);
    assert!(matches!(result, Err(WebError::Certificate)), "{result:?}");
    assert!(right.fetch("/").is_ok());
}

#[test]
fn a_transfer_ends_at_once_when_it_is_stopped() {
    let server = Server::new("stopped", |request, stream| {
        if request.starts_with("GET /body") {
            say(stream, "HTTP/1.1 200 OK\r\n\r\nbegun");
            let _ = stream.flush();
        }
        thread::sleep(Duration::from_secs(10));
    });
    for path in ["/silent", "/body"] {
        let bounds = server.bounds();
        let stop: Arc<Stop> = Arc::clone(&bounds.stop);
        let start = Instant::now();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            stop.stop();
        });
        let result = fetch(&names(&[&[OPEN]]), &server.address(path), &bounds);
        assert!(
            matches!(result, Err(WebError::Stopped)),
            "{path}: {result:?}"
        );
        assert!(start.elapsed() < Duration::from_secs(5), "{path}");
        // One that is stopped does not begin.
        let result = fetch(&names(&[&[OPEN]]), &server.address(path), &bounds);
        assert!(
            matches!(result, Err(WebError::Stopped)),
            "{path}: {result:?}"
        );
    }
}

#[test]
fn a_file_is_sent_with_its_name_and_the_answer_comes_back() {
    let server = Server::new("sent", |request, stream| {
        let lower = request.to_ascii_lowercase();
        for line in [
            "content-type: application/octet-stream",
            "content-length: 70000",
            "souledit-name: b%c3%bccher%0a1.schem",
            "souledit-format: sponge.3",
        ] {
            assert!(
                lower.contains(&format!("\r\n{line}\r\n")),
                "{line} in {request}"
            );
        }
        let mut body = vec![0; 70_000];
        stream.read_exact(&mut body).unwrap();
        assert_eq!(body, vec![b'y'; 70_000]);
        match request.split(' ').nth(1).unwrap() {
            "/up?key=k" => say(
                stream,
                "HTTP/1.1 201 Created\r\nContent-Length: 21\r\n\r\nhttps://example.com/1",
            ),
            "/long" => say(
                stream,
                &format!("HTTP/1.1 200 OK\r\n\r\n{}", "a".repeat(100_000)),
            ),
            "/odd" => {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n\xff");
            }
            "/moved" => say(
                stream,
                "HTTP/1.1 307 Moved\r\nLocation: /up?key=k\r\nContent-Length: 0\r\n\r\n",
            ),
            _ => say(stream, "HTTP/1.1 500 No\r\nContent-Length: 0\r\n\r\n"),
        }
    });
    let send = |path: &str| {
        let mut file = blank(&server.authority.file);
        file.write_all(&vec![b'y'; 70_000]).unwrap();
        let what = Upload {
            name: "Bücher\n1.schem".to_owned(),
            format: "sponge.3",
            file,
        };
        names(&[&[OPEN]]).send(&server.address(path), &server.bounds(), what)
    };
    assert_eq!(send("/up?key=k").unwrap(), "https://example.com/1");
    for bad in ["/long", "/odd"] {
        let result = send(bad);
        assert!(matches!(result, Err(WebError::Cut)), "{bad}: {result:?}");
    }
    assert!(matches!(send("/moved"), Err(WebError::Status(307))));
    assert!(matches!(send("/no"), Err(WebError::Status(500))));
}
