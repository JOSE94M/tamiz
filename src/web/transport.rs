//! Transporte de `tamiz web`: DNS del sistema, TCP, TLS y HTTP/1.1 con topes.
//! Un GET por conexión. El plazo es absoluto: se recalcula antes de cada operación,
//! así que un servidor que envía a cuentagotas no lo alarga.

use super::{Conn, Connector, Resolver, Response, expired, remote};
use crate::error::{Code, Res, TzError};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{self, BufRead, BufReader, Cursor, ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use url::{Host, Url};

/// Cabeceras de una respuesta, con la línea de estado. También topa los trailers.
const MAX_HEADERS: usize = 32 << 10;
const MAX_BODY: usize = 8 << 20;
/// Datos y marcas de un cuerpo `chunked`.
const MAX_CHUNKED: usize = 2 * MAX_BODY;
const MAX_CHUNK_LINE: usize = 1 << 10;

/// Resolución del sistema. `getaddrinfo` no admite plazo: se espera en otro hilo,
/// que puede seguir vivo hasta que el proceso termine.
pub struct SystemDns;

impl Resolver for SystemDns {
    fn resolve(&mut self, host: &str, deadline: Instant) -> Res<Vec<IpAddr>> {
        let (tx, rx) = mpsc::channel();
        let host = host.to_string();
        std::thread::Builder::new()
            .spawn(move || {
                let found = (host.as_str(), 0).to_socket_addrs();
                let _ = tx.send(found.map(|addrs| addrs.map(|a| a.ip()).collect()));
            })
            .map_err(|_| {
                TzError::new(
                    Code::Limit,
                    "not enough memory to start DNS resolution",
                    "raise --max-mem-mb",
                )
            })?;
        match rx.recv_timeout(left(deadline).map_err(|_| expired())?) {
            Ok(found) => found.map_err(|_| remote("DNS resolution failed")),
            Err(_) => Err(expired()),
        }
    }
}

pub struct Net {
    tls: Arc<ClientConfig>,
}

impl Net {
    /// Confía en las raíces de Mozilla incluidas en el binario, no en las del sistema.
    pub fn new() -> Net {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        Net::with_roots(roots)
    }

    fn with_roots(roots: RootCertStore) -> Net {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("aws-lc-rs supports the default TLS versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        tls.resumption = rustls::client::Resumption::disabled();
        Net { tls: Arc::new(tls) }
    }
}

impl Connector for Net {
    type Conn = Link;
    fn connect(&mut self, addr: SocketAddr, deadline: Instant) -> Res<Link> {
        let wait = left(deadline).map_err(|_| expired())?;
        let sock =
            TcpStream::connect_timeout(&addr, wait).map_err(|e| failed(&e, "connection failed"))?;
        Ok(Link {
            sock,
            tls: self.tls.clone(),
        })
    }
}

pub struct Link {
    sock: TcpStream,
    tls: Arc<ClientConfig>,
}

impl Conn for Link {
    fn peer(&self) -> Res<SocketAddr> {
        self.sock
            .peer_addr()
            .map_err(|_| remote("connection closed by the server"))
    }

    fn get(self, url: &Url, deadline: Instant) -> Res<Response> {
        let mut sock = Timed {
            sock: self.sock,
            deadline,
        };
        if url.scheme() != "https" {
            return exchange(sock, url);
        }
        let name = match url.host() {
            Some(Host::Domain(name)) => ServerName::try_from(name.to_string()).ok(),
            Some(Host::Ipv4(ip)) => Some(IpAddr::V4(ip).into()),
            Some(Host::Ipv6(ip)) => Some(IpAddr::V6(ip).into()),
            None => None,
        };
        let mut tls = name
            .and_then(|name| ClientConnection::new(self.tls, name).ok())
            .ok_or_else(|| remote("host name is not valid for TLS"))?;
        // El certificado se verifica aquí, antes de enviar la petición.
        while tls.is_handshaking() {
            tls.complete_io(&mut sock)
                .map_err(|e| failed(&e, "TLS handshake or certificate verification failed"))?;
        }
        exchange(StreamOwned::new(tls, sock), url)
    }
}

/// Socket con plazo absoluto.
struct Timed {
    sock: TcpStream,
    deadline: Instant,
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.sock.set_read_timeout(Some(left(self.deadline)?))?;
        self.sock.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.sock.set_write_timeout(Some(left(self.deadline)?))?;
        self.sock.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn left(deadline: Instant) -> io::Result<Duration> {
    match deadline.saturating_duration_since(Instant::now()) {
        Duration::ZERO => Err(ErrorKind::TimedOut.into()),
        left => Ok(left),
    }
}

/// Error de E/S sin el texto original, que puede llevar datos del servidor.
fn failed(e: &io::Error, msg: &str) -> TzError {
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => expired(),
        _ => remote(msg),
    }
}

fn read_failed(e: io::Error) -> TzError {
    failed(&e, "connection lost while reading the response")
}

fn malformed() -> TzError {
    remote("malformed HTTP response")
}

fn too_big(what: &str, max: usize) -> TzError {
    TzError::new(
        Code::Limit,
        format!("{what} exceeds {max} bytes"),
        "the limit is fixed; ask the user for a local copy or a smaller page",
    )
}

enum Framing {
    Length(usize),
    Chunked,
    UntilClose,
}

fn exchange(mut stream: impl Read + Write, url: &Url) -> Res<Response> {
    // `Url` ya codifica espacios y saltos de línea: no pueden inyectar cabeceras.
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    let request = format!(
        "GET {}{query} HTTP/1.1\r\nHost: {}\r\nUser-Agent: tamiz/{}\r\nAccept: text/html, application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        url.path(),
        url.host_str().unwrap_or_default(),
        env!("CARGO_PKG_VERSION"),
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|e| failed(&e, "connection lost while sending the request"))?;

    let mut head = Vec::new();
    let (mut response, framing, end) = loop {
        let start = head.len();
        if start == MAX_HEADERS {
            return Err(too_big("response header", MAX_HEADERS));
        }
        let mut buf = [0; 4096];
        let room = buf.len().min(MAX_HEADERS - start);
        match stream.read(&mut buf[..room]) {
            Ok(0) => return Err(malformed()),
            Ok(n) => head.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(read_failed(e)),
        }
        if head[0] != b'H' {
            return Err(malformed());
        }
        // Solo se analiza al llegar la línea vacía final: a cuentagotas no se repite.
        let tail = &head[start.saturating_sub(2)..];
        let ended =
            tail.windows(2).any(|w| w == b"\n\n") || tail.windows(3).any(|w| w == b"\n\r\n");
        if ended && let Some(parsed) = parse_head(&head)? {
            break parsed;
        }
    };
    // El cuerpo de una redirección o de un error no se lee.
    if response.status == 200 {
        // Antes de leer: un PDF grande no es «demasiado grande», sino no admitido.
        super::kind_of(response.content_type.as_deref())?;
        let rest = Cursor::new(head.split_off(end)).chain(stream);
        response.body = read_body(BufReader::new(rest), framing)?;
    }
    Ok(response)
}

/// `None` si faltan bytes; si no, la respuesta sin cuerpo y dónde empieza este.
fn parse_head(head: &[u8]) -> Res<Option<(Response, Framing, usize)>> {
    let mut slots = [httparse::EMPTY_HEADER; 256];
    let mut parsed = httparse::Response::new(&mut slots);
    let end = match parsed.parse(head) {
        Ok(httparse::Status::Complete(end)) => end,
        Ok(httparse::Status::Partial) => return Ok(None),
        Err(httparse::Error::TooManyHeaders) => {
            return Err(too_big("response header", MAX_HEADERS));
        }
        Err(_) => return Err(malformed()),
    };
    let all = |name: &str| -> Vec<&[u8]> {
        let same = parsed
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name));
        same.map(|h| h.value.trim_ascii()).collect()
    };
    // Repetidas serían ambiguas: otro cliente podría leer la otra.
    let one = |name: &str| match all(name)[..] {
        [] => Ok(None),
        [value] => std::str::from_utf8(value)
            .map(Some)
            .map_err(|_| malformed()),
        _ => Err(malformed()),
    };
    let status = parsed.code.ok_or_else(malformed)?;
    if status == 200
        && all("content-encoding")
            .iter()
            .any(|v| !v.eq_ignore_ascii_case(b"identity"))
    {
        return Err(TzError::new(
            Code::Unsupported,
            "compressed response was not requested",
            "ask the user for a local copy",
        ));
    }
    let framing = match (one("transfer-encoding")?, one("content-length")?) {
        (None, None) => Framing::UntilClose,
        (Some(te), None) if te.eq_ignore_ascii_case("chunked") => Framing::Chunked,
        (None, Some(n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            // Si no cabe en `usize`, tampoco en el tope.
            Framing::Length(n.parse().unwrap_or(usize::MAX))
        }
        _ => return Err(malformed()),
    };
    let response = Response {
        status,
        location: one("location")?.map(Into::into),
        content_type: one("content-type")?.map(Into::into),
        body: Vec::new(),
    };
    Ok(Some((response, framing, end)))
}

fn read_body(mut r: impl BufRead, framing: Framing) -> Res<Vec<u8>> {
    let mut body = Vec::new();
    match framing {
        Framing::Length(n) if n > MAX_BODY => return Err(too_big("response body", MAX_BODY)),
        Framing::Length(n) => read_exactly(&mut r, n, &mut body)?,
        Framing::UntilClose => {
            r.take(MAX_BODY as u64 + 1)
                .read_to_end(&mut body)
                .map_err(read_failed)?;
            if body.len() > MAX_BODY {
                return Err(too_big("response body", MAX_BODY));
            }
        }
        Framing::Chunked => {
            let mut received = 0;
            loop {
                let line = read_line(&mut r)?;
                let digits = line.split(|b| *b == b';').next().unwrap_or_default();
                let size = std::str::from_utf8(digits.trim_ascii_end())
                    .ok()
                    .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or_else(malformed)?;
                let size = usize::from_str_radix(size, 16).unwrap_or(usize::MAX);
                if size > MAX_BODY - body.len() {
                    return Err(too_big("response body", MAX_BODY));
                }
                if size == 0 {
                    break;
                }
                received += line.len() + size;
                if received > MAX_CHUNKED {
                    return Err(too_big("chunked response", MAX_CHUNKED));
                }
                read_exactly(&mut r, size, &mut body)?;
                if !read_line(&mut r)?.is_empty() {
                    return Err(malformed());
                }
            }
            let mut trailers = 0;
            loop {
                let line = read_line(&mut r)?;
                if line.is_empty() {
                    break;
                }
                trailers += line.len() + 2;
                if trailers > MAX_HEADERS {
                    return Err(too_big("response trailer", MAX_HEADERS));
                }
            }
        }
    }
    Ok(body)
}

/// Añade `n` bytes a `body`. Reserva según llegan, no según lo declarado.
fn read_exactly(r: &mut impl BufRead, n: usize, body: &mut Vec<u8>) -> Res<()> {
    match r.take(n as u64).read_to_end(body).map_err(read_failed)? {
        read if read == n => Ok(()),
        _ => Err(remote("response body is shorter than declared")),
    }
}

/// Línea de `chunked` sin su CRLF.
fn read_line(r: &mut impl BufRead) -> Res<Vec<u8>> {
    let mut line = Vec::new();
    r.take(MAX_CHUNK_LINE as u64)
        .read_until(b'\n', &mut line)
        .map_err(read_failed)?;
    match line.strip_suffix(b"\r\n") {
        Some(text) => Ok(text.to_vec()),
        None => Err(malformed()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{CertificateParams, KeyPair};
    use rustls::pki_types::CertificateDer;
    use rustls::{ServerConfig, ServerConnection};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    const PLENTY: Duration = Duration::from_secs(20);

    fn read_request(stream: &mut impl Read) -> String {
        let mut got = Vec::new();
        let mut byte = [0];
        while !got.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
            got.push(byte[0]);
        }
        String::from_utf8(got).unwrap()
    }

    /// Servidor de una conexión. Devuelve la petición recibida.
    fn serve(
        answer: impl FnOnce(&mut TcpStream) + Send + 'static,
    ) -> (SocketAddr, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut sock = listener.accept().unwrap().0;
            let request = read_request(&mut sock);
            answer(&mut sock);
            request
        });
        (addr, server)
    }

    fn get(net: &mut Net, addr: SocketAddr, url: &str, budget: Duration) -> Res<Response> {
        let deadline = Instant::now() + budget;
        let link = net.connect(addr, deadline)?;
        assert_eq!(link.peer()?, addr);
        link.get(&Url::parse(url).unwrap(), deadline)
    }

    /// Respuesta a unos bytes fijos por HTTP.
    fn reply(bytes: impl Into<Vec<u8>>) -> Res<Response> {
        let mut bytes = bytes.into();
        // Un 200 sin tipo lleva HTML: aquí se prueba el transporte, no el tipo.
        let line = b"HTTP/1.1 200 OK\r\n";
        if bytes.starts_with(line) && !bytes.windows(13).any(|w| w == b"Content-Type:") {
            bytes.splice(line.len()..line.len(), *b"Content-Type: text/html\r\n");
        }
        let (addr, server) = serve(move |sock| {
            let _ = sock.write_all(&bytes);
        });
        let result = get(&mut Net::new(), addr, "http://a.test/", PLENTY);
        server.join().unwrap();
        result
    }
    fn code(result: Res<Response>) -> Option<Code> {
        result.err().map(|e| e.code)
    }
    fn body(result: Res<Response>) -> Vec<u8> {
        result.unwrap().body
    }

    #[test]
    fn request_is_minimal_and_anonymous() {
        let (addr, server) = serve(|sock| {
            let _ = sock.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 4\r\n\r\nhola",
            );
        });
        let url = "http://a.test/r u%0d%0aX: y?q=1 2#parte";
        let got = get(&mut Net::new(), addr, url, PLENTY).unwrap();
        assert_eq!((got.status, &got.body[..]), (200, &b"hola"[..]));
        assert_eq!(got.content_type.as_deref(), Some("text/html"));
        assert_eq!(
            server.join().unwrap(),
            format!(
                "GET /r%20u%0d%0aX:%20y?q=1%202 HTTP/1.1\r\nHost: a.test\r\nUser-Agent: tamiz/{}\r\nAccept: text/html, application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn body_limit_is_exact_in_every_framing() {
        let full = vec![b'x'; MAX_BODY + 1];
        let framed = |n: usize, framing: &str| {
            let mut out = match framing {
                "length" => format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\n\r\n"),
                "chunked" => format!(
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n{:x}\r\n",
                    n - 1
                ),
                _ => "HTTP/1.1 200 OK\r\n\r\n".into(),
            }
            .into_bytes();
            let first = usize::from(framing == "chunked");
            out.extend_from_slice(&full[..n - first]);
            if framing == "chunked" {
                out.extend_from_slice(b"\r\n0\r\n\r\n");
            }
            out
        };
        for framing in ["length", "chunked", "close"] {
            assert_eq!(
                body(reply(framed(MAX_BODY, framing))).len(),
                MAX_BODY,
                "{framing}"
            );
            let over = code(reply(framed(MAX_BODY + 1, framing)));
            assert_eq!(over, Some(Code::Limit), "{framing}");
        }
        // El tamaño declarado basta para rechazar, aunque no quepa en un entero.
        for n in ["8388609", "99999999999999999999999999"] {
            let declared = format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\n\r\n");
            assert_eq!(code(reply(declared)), Some(Code::Limit), "{n}");
        }
    }

    #[test]
    fn header_limit_is_exact() {
        let sized = |n: usize| {
            let (start, end) = (
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nX: ",
                "\r\n\r\n",
            );
            let pad = "x".repeat(n - start.len() - end.len());
            format!("{start}{pad}{end}ok")
        };
        assert_eq!(body(reply(sized(MAX_HEADERS))), b"ok");
        assert_eq!(code(reply(sized(MAX_HEADERS + 1))), Some(Code::Limit));
        let many = "a: b\r\n".repeat(300);
        let many = format!("HTTP/1.1 200 OK\r\n{many}\r\n");
        assert_eq!(code(reply(many)), Some(Code::Limit));
    }

    #[test]
    fn chunked_is_decoded_and_bounded() {
        let chunked = |rest: &str| {
            reply(format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n{rest}"
            ))
        };
        let ok = "4\r\nhola\r\n00A;ext=1\r\n, mundo!\r\n\r\n0\r\nX-Fin: 1\r\n\r\n";
        assert_eq!(body(chunked(ok)), b"hola, mundo!\r\n"[..].to_vec());
        for bad in [
            "",
            "4\r\nho",
            "4\r\nholaX\r\n0\r\n\r\n",
            "\r\n",
            "+4\r\nhola\r\n0\r\n\r\n",
            "0x4\r\nhola\r\n0\r\n\r\n",
            "-1\r\n",
            "4\nhola\n0\n\n",
            "4\r\nhola\r\n",
            "4\r\nhola\r\n0\r\n",
        ] {
            assert_eq!(code(chunked(bad)), Some(Code::Io), "{bad:?}");
        }
        // El cuerpo máximo cabe aunque venga en trozos de un byte.
        let tiny = "1\r\nx\r\n".repeat(MAX_BODY) + "0\r\n\r\n";
        assert_eq!(body(chunked(&tiny)).len(), MAX_BODY);
        assert_eq!(code(chunked("ffffffffffffffffffff\r\n")), Some(Code::Limit));
        let trailers = "X: 0123456789\r\n".repeat(MAX_HEADERS / 15 + 1);
        assert_eq!(
            code(chunked(&format!("0\r\n{trailers}\r\n"))),
            Some(Code::Limit)
        );
        let padded = format!("1;{}\r\nx\r\n", "e".repeat(1000)).repeat(MAX_CHUNKED / 1000);
        assert_eq!(code(chunked(&padded)), Some(Code::Limit));
    }

    #[test]
    fn ambiguous_or_broken_responses_are_rejected() {
        for head in [
            "Content-Length: 4\r\nTransfer-Encoding: chunked",
            "Content-Length: 4\r\nContent-Length: 5",
            "Content-Length: +4",
            "Content-Length: -1",
            "Content-Length:",
            "Content-Length: 9",
            "Transfer-Encoding: gzip, chunked",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
            "Content-Type: text/html\r\nContent-Type: text/plain",
            "Location: /a\r\nLocation: /b",
            "Sin dos puntos",
        ] {
            let answer = format!("HTTP/1.1 200 OK\r\n{head}\r\n\r\nhola");
            assert_eq!(code(reply(answer)), Some(Code::Io), "{head}");
        }
        for raw in [
            "",
            "HTTP/1.1 200 OK\r\n",
            "SSH-2.0-x\r\n\r\n",
            "\r\n\r\nHTTP/1.1 200 OK\r\n\r\n",
            "HTTP/2 200\r\n\r\n",
        ] {
            assert_eq!(code(reply(raw)), Some(Code::Io), "{raw:?}");
        }
    }

    #[test]
    fn encoded_bodies_are_rejected() {
        for encoding in [
            "gzip",
            "br",
            "identity, gzip",
            "identity\r\nContent-Encoding: gzip",
        ] {
            let answer = format!("HTTP/1.1 200 OK\r\nContent-Encoding: {encoding}\r\n\r\nx");
            assert_eq!(code(reply(answer)), Some(Code::Unsupported), "{encoding}");
        }
        let plain = "HTTP/1.1 200 OK\r\nContent-Encoding: Identity\r\n\r\nx";
        assert_eq!(body(reply(plain)), b"x");
    }

    #[test]
    fn redirect_body_is_not_read() {
        let answer = "HTTP/1.1 302 Found\r\nLocation: /b\r\nContent-Length: 999999999\r\n\r\nx";
        let got = reply(answer).unwrap();
        assert_eq!((got.status, got.location.as_deref()), (302, Some("/b")));
        assert!(got.body.is_empty());
    }

    #[test]
    fn slow_servers_do_not_extend_the_deadline() {
        let drip = |head: &'static str, byte: &'static [u8]| {
            let (addr, _server) = serve(move |sock| {
                let _ = sock.write_all(head.as_bytes());
                while sock.write_all(byte).is_ok() {
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            (addr, "http://a.test/")
        };
        let mute = TcpListener::bind("127.0.0.1:0").unwrap();
        for (addr, url) in [
            drip("", b"H"),
            drip("HTTP/1.1 200 OK\r\n", b"a: b\r\n"),
            drip("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n", b"x"),
            drip(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nTransfer-Encoding: chunked\r\n\r\n",
                b"1\r\nx\r\n",
            ),
            // Acepta la conexión y no contesta: ni a HTTP ni al saludo TLS.
            (mute.local_addr().unwrap(), "http://a.test/"),
            (mute.local_addr().unwrap(), "https://a.test/"),
        ] {
            let start = Instant::now();
            let result = get(&mut Net::new(), addr, url, Duration::from_millis(200));
            assert_eq!(code(result), Some(Code::Timeout), "{url}");
            assert!(start.elapsed() < Duration::from_secs(2), "{url}");
        }
    }

    #[test]
    fn refused_connection_is_an_io_error() {
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let result = get(&mut Net::new(), addr, "http://a.test/", PLENTY);
        assert_eq!(code(result), Some(Code::Io));
    }

    #[test]
    fn system_dns_honours_the_deadline() {
        let expired = SystemDns.resolve("localhost", Instant::now());
        assert_eq!(expired.unwrap_err().code, Code::Timeout);
        let found = SystemDns.resolve("localhost", Instant::now() + PLENTY);
        assert!(found.unwrap().iter().all(|ip| ip.is_loopback()));
    }

    /// Certificado autofirmado que hace también de raíz.
    fn identity(names: &[&str], expired: bool) -> (CertificateDer<'static>, Arc<ServerConfig>) {
        let names: Vec<_> = names.iter().map(|n| n.to_string()).collect();
        let mut params = CertificateParams::new(names).unwrap();
        if expired {
            params.not_after = rcgen::date_time_ymd(2020, 1, 1);
        }
        let key = KeyPair::generate().unwrap();
        let cert = params.self_signed(&key).unwrap().der().clone();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], key.serialize_der().try_into().unwrap())
            .unwrap();
        (cert, Arc::new(config))
    }
    fn trusting(cert: &CertificateDer<'static>) -> Net {
        let mut roots = RootCertStore::empty();
        roots.add(cert.clone()).unwrap();
        Net::with_roots(roots)
    }
    /// Atiende una conexión TLS. Devuelve la petición, vacía si no llegó ninguna.
    fn serve_tls(
        listener: TcpListener,
        config: Arc<ServerConfig>,
        answer: &str,
        close: bool,
    ) -> JoinHandle<String> {
        let answer = answer.to_string();
        std::thread::spawn(move || {
            let sock = listener.accept().unwrap().0;
            let conn = ServerConnection::new(config).unwrap();
            let mut tls = StreamOwned::new(conn, sock);
            let request = read_request(&mut tls);
            if !request.is_empty() {
                let _ = tls.write_all(answer.as_bytes());
                if close {
                    tls.conn.send_close_notify();
                }
                let _ = tls.flush();
            }
            request
        })
    }
    fn get_tls(
        net: &mut Net,
        config: &Arc<ServerConfig>,
        answer: &str,
        close: bool,
    ) -> (Res<Response>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = serve_tls(listener, config.clone(), answer, close);
        let result = get(net, addr, "https://a.test/", PLENTY);
        (result, server.join().unwrap())
    }

    #[test]
    fn tls_is_verified_before_sending_the_request() {
        let answer = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\nhola";
        let (good, good_config) = identity(&["a.test"], false);
        let (other, other_config) = identity(&["b.test"], false);
        let (old, old_config) = identity(&["a.test"], true);
        let (result, request) = get_tls(&mut trusting(&good), &good_config, answer, true);
        assert_eq!(body(result), b"hola");
        assert!(request.starts_with("GET / HTTP/1.1\r\nHost: a.test\r\n"));
        for (case, mut net, config) in [
            ("otro nombre", trusting(&other), &other_config),
            ("raíz desconocida", Net::new(), &good_config),
            ("caducado", trusting(&old), &old_config),
        ] {
            let (result, request) = get_tls(&mut net, config, answer, true);
            assert_eq!(code(result), Some(Code::Io), "{case}");
            assert_eq!(request, "", "{case}");
        }
    }

    #[test]
    fn truncated_tls_body_is_not_a_document() {
        let (cert, config) = identity(&["a.test"], false);
        let answer = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\nhola";
        let (result, _) = get_tls(&mut trusting(&cert), &config, answer, false);
        assert_eq!(code(result), Some(Code::Io));
    }

    /// De extremo a extremo con DNS del sistema, puertos 80 y 443 e IP públicas
    /// asignadas dentro de un espacio de red propio: `scripts/test_web_net.sh`.
    #[test]
    #[ignore = "necesita el espacio de red de scripts/test_web_net.sh"]
    fn isolated_network() {
        const A: &str = "93.184.215.14";
        const B: &str = "8.8.8.8";
        let fetch = |url: &str, net: &mut Net, budget| {
            super::super::fetch(url, &mut SystemDns, net, Instant::now() + budget)
        };
        let bind = |ip: &str, port: u16| TcpListener::bind((ip, port)).unwrap();
        let (cert, config) = identity(&["b.test"], false);
        let mut net = trusting(&cert);

        // HTTP en una IP redirige a HTTPS en otra; el par y el nombre son los reales.
        let plain = bind(A, 80);
        let first = std::thread::spawn(move || {
            let (mut sock, _) = plain.accept().unwrap();
            assert_eq!(sock.local_addr().unwrap().to_string(), format!("{A}:80"));
            let request = read_request(&mut sock);
            let _ = sock.write_all(b"HTTP/1.1 301 M\r\nLocation: https://b.test/fin\r\n\r\n");
            request
        });
        let second = serve_tls(
            bind(B, 443),
            config.clone(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\nhola",
            true,
        );
        let (url, _, body) = fetch("http://a.test/", &mut net, PLENTY).unwrap();
        assert_eq!(
            (url.as_str(), &body[..]),
            ("https://b.test/fin", &b"hola"[..])
        );
        assert!(first.join().unwrap().contains("Host: a.test\r\n"));
        assert!(
            second
                .join()
                .unwrap()
                .starts_with("GET /fin HTTP/1.1\r\nHost: b.test\r\n")
        );

        // El nombre interno existe y hay quien escucha: no llega ninguna conexión.
        for (url, ip) in [
            ("http://interno.test/", "10.0.0.1"),
            ("http://mixto.test/", A),
            ("http://localhost/", "127.0.0.1"),
            ("http://10.0.0.1/", "10.0.0.1"),
        ] {
            let trap = bind(ip, 80);
            trap.set_nonblocking(true).unwrap();
            let denied = fetch(url, &mut net, PLENTY).unwrap_err();
            assert_eq!(denied.code, Code::Args, "{url}");
            let nobody = trap.accept().unwrap_err();
            assert_eq!(nobody.kind(), ErrorKind::WouldBlock, "{url}");
        }

        // Ni DNS ni TCP contestan: un solo plazo.
        for url in ["http://sin-respuesta.test/", "http://1.1.1.1/"] {
            let start = Instant::now();
            let late = fetch(url, &mut net, Duration::from_millis(500)).unwrap_err();
            assert_eq!(late.code, Code::Timeout, "{url}");
            assert!(start.elapsed() < Duration::from_secs(2), "{url}");
        }
    }
}
