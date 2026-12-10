//! `tamiz web` (R-15): lee una URL pública. Aquí está la política: qué destinos se
//! permiten, cómo se siguen las redirecciones y qué tipos se admiten. DNS, TCP, TLS y
//! HTTP están en `transport`. Contrato en `docs/WEB.md`.
//!
//! Los errores de los traits salen tal cual: quien los implemente no debe citar en
//! ellos la URL ni datos del servidor.

mod transport;

use crate::error::{Code, Res, TzError};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};
use url::{Host, Url};

/// Plazo de toda la lectura, desde antes de DNS hasta el último byte.
const NETWORK_MS: u64 = 10_000;
/// Redirecciones que se siguen como máximo.
const MAX_REDIRECTS: usize = 3;

/// Resuelve un nombre. Se llama una sola vez por salto.
pub trait Resolver {
    fn resolve(&mut self, host: &str, deadline: Instant) -> Res<Vec<IpAddr>>;
}

/// Abre una conexión a la dirección exacta que recibe: no resuelve nombres ni
/// consulta proxies. Conectar no envía datos de la petición.
pub trait Connector {
    type Conn: Conn;
    fn connect(&mut self, addr: SocketAddr, deadline: Instant) -> Res<Self::Conn>;
}

/// Conexión abierta. `get` verifica TLS contra el nombre de `url` si es HTTPS, hace
/// un único GET y no sigue redirecciones.
pub trait Conn {
    fn peer(&self) -> Res<SocketAddr>;
    fn get(self, url: &Url, deadline: Instant) -> Res<Response>;
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Html,
    Json,
}

/// Documento recibido, listo para el parser de su tipo.
pub struct Page {
    /// Esquema y host finales: la procedencia, sin ruta ni consulta.
    pub origin: String,
    pub kind: Kind,
    pub text: String,
}

/// Lee una URL con la red real. `timeout_ms` solo puede acortar el plazo de red.
pub fn read(url: &str, timeout_ms: u64) -> Res<Page> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.min(NETWORK_MS));
    let (url, kind, body) = fetch(
        url,
        &mut transport::SystemDns,
        &mut transport::Net::new(),
        deadline,
    )?;
    if body.is_empty() {
        return Err(TzError::new(
            Code::Empty,
            "web response has no content",
            "check the URL or ask the user for a local copy",
        ));
    }
    let text = String::from_utf8(body).map_err(|_| unsupported())?;
    // Igual que en local: con nulos no es texto.
    if text.contains('\0') {
        return Err(unsupported());
    }
    Ok(Page {
        origin: url.origin().ascii_serialization(),
        kind,
        text: match text.strip_prefix('\u{feff}') {
            Some(rest) => rest.to_string(),
            None => text,
        },
    })
}

/// Tipo según `Content-Type`, nunca según los bytes ni la ruta: el servidor no puede
/// llevar el contenido a otro parser.
fn kind_of(content_type: Option<&str>) -> Res<Kind> {
    let mut parts = content_type.unwrap_or_default().split(';').map(str::trim);
    let kind = match parts
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "text/html" => Kind::Html,
        "application/json" => Kind::Json,
        _ => return Err(unsupported()),
    };
    let utf8 = parts
        .filter_map(|p| p.split_once('='))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
        .all(|(_, value)| {
            let value = value.trim().trim_matches('"');
            ["utf-8", "utf8", "us-ascii"]
                .iter()
                .any(|ok| value.eq_ignore_ascii_case(ok))
        });
    if utf8 { Ok(kind) } else { Err(unsupported()) }
}

fn unsupported() -> TzError {
    TzError::new(
        Code::Unsupported,
        "web response is not UTF-8 HTML or JSON",
        "ask the user to download the file and run `tamiz FILE`",
    )
}

/// Lee `url` siguiendo redirecciones. Valida cada salto antes de conectar y
/// devuelve la URL final, el tipo y el cuerpo. Los errores no citan la URL ni al servidor.
pub fn fetch<R: Resolver, C: Connector>(
    url: &str,
    resolver: &mut R,
    connector: &mut C,
    deadline: Instant,
) -> Res<(Url, Kind, Vec<u8>)> {
    let mut url = Url::parse(url).map_err(|_| denied("URL is not valid"))?;
    let mut redirects = 0;
    loop {
        let addr = in_time(allowed_addr(&url, resolver, deadline), deadline)?;
        let conn = in_time(connector.connect(addr, deadline), deadline)?;
        if in_time(conn.peer(), deadline)? != addr {
            return Err(remote("connected peer is not the validated address"));
        }
        let response = in_time(conn.get(&url, deadline), deadline)?;
        match response.status {
            200 => {
                let kind = kind_of(response.content_type.as_deref())?;
                return Ok((url, kind, response.body));
            }
            301 | 302 | 303 | 307 | 308 => {}
            status => return Err(remote(format!("server answered HTTP status {status}"))),
        }
        if redirects == MAX_REDIRECTS {
            return Err(TzError::new(
                Code::Limit,
                format!("more than {MAX_REDIRECTS} redirects"),
                "ask the user for the final URL",
            ));
        }
        redirects += 1;
        let next = response
            .location
            .and_then(|location| url.join(&location).ok())
            .ok_or_else(|| remote("redirect without a valid Location"))?;
        if url.scheme() == "https" && next.scheme() == "http" {
            return Err(denied("redirect from HTTPS to HTTP"));
        }
        url = next;
    }
}

/// Dirección a la que se puede conectar para `url`. Basta una dirección no pública
/// en la respuesta DNS para rechazar el destino entero.
fn allowed_addr(url: &Url, resolver: &mut impl Resolver, deadline: Instant) -> Res<SocketAddr> {
    let port = match url.scheme() {
        "http" => 80,
        "https" => 443,
        _ => return Err(denied("only http and https URLs are allowed")),
    };
    // `Url` ya elimina el puerto cuando es el estándar del esquema.
    if url.port().is_some() {
        return Err(denied("only standard ports (80, 443) are allowed"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(denied("URLs with credentials are not allowed"));
    }
    let ips = match url.host() {
        Some(Host::Domain(name)) => resolver.resolve(name, deadline)?,
        Some(Host::Ipv4(ip)) => vec![IpAddr::V4(ip)],
        Some(Host::Ipv6(ip)) => vec![IpAddr::V6(ip)],
        None => return Err(denied("URL has no host")),
    };
    if !ips.iter().all(|ip| is_public(*ip)) {
        return Err(denied("host resolves to a non-public address"));
    }
    let ip = ips.first().ok_or_else(|| remote("host has no addresses"))?;
    Ok(SocketAddr::new(*ip, port))
}

/// Vencido el plazo, el resultado de la etapa no cuenta, ni siquiera si es un error.
fn in_time<T>(result: Res<T>, deadline: Instant) -> Res<T> {
    if Instant::now() >= deadline {
        return Err(expired());
    }
    result
}

fn expired() -> TzError {
    TzError::new(
        Code::Timeout,
        "web request exceeded its time limit",
        "retry later or ask the user for a local copy",
    )
}

fn denied(msg: &str) -> TzError {
    TzError::new(
        Code::Args,
        msg,
        "use a public http(s) URL without credentials or custom port",
    )
}

fn remote(msg: impl Into<String>) -> TzError {
    TzError::new(
        Code::Io,
        msg,
        "check the URL or ask the user for a local copy",
    )
}

/// Unicast pública según los registros de direcciones especiales de IANA.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224.., ..]
            | [100, 64..=127, ..]
            | [168, 63, 129, 16] // servicio interno de Azure en una IP pública
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [192, 168, ..]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    )
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = || Ipv4Addr::from((u32::from(s[6]) << 16) | u32::from(s[7]));
    match s {
        // IPv4 mapeada y NAT64: cuenta la dirección IPv4 que llevan dentro.
        [0, 0, 0, 0, 0, 0xffff, ..] | [0x64, 0xff9b, 0, 0, 0, 0, ..] => is_public_v4(embedded()),
        // Protocolos IETF (Teredo y otros), documentación y 6to4.
        [0x2001, ..=0x1ff | 0xdb8, ..] | [0x2002, ..] | [0x3fff, ..=0xfff, ..] => false,
        // Solo 2000::/3 está asignado a unicast global.
        [first, ..] => first & 0xe000 == 0x2000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::rc::Rc;
    use std::time::Duration;

    const A: &str = "93.184.215.14";
    const B: &str = "8.8.8.8";

    /// Red simulada: registra cada resolución, conexión y petición. No abre sockets.
    #[derive(Default)]
    struct Log {
        resolved: Vec<String>,
        connected: Vec<SocketAddr>,
        sent: Vec<String>,
    }
    struct Dns {
        names: HashMap<&'static str, Vec<IpAddr>>,
        next: VecDeque<Vec<IpAddr>>,
        delay: Duration,
        log: Rc<RefCell<Log>>,
    }
    impl Resolver for Dns {
        fn resolve(&mut self, host: &str, _: Instant) -> Res<Vec<IpAddr>> {
            self.log.borrow_mut().resolved.push(host.into());
            std::thread::sleep(self.delay);
            if let Some(ips) = self.next.pop_front() {
                return Ok(ips);
            }
            Ok(self.names.get(host).cloned().unwrap_or_default())
        }
    }
    struct Net {
        replies: Rc<RefCell<VecDeque<Response>>>,
        peer: Option<SocketAddr>,
        delay: Duration,
        log: Rc<RefCell<Log>>,
    }
    struct FakeConn {
        peer: SocketAddr,
        replies: Rc<RefCell<VecDeque<Response>>>,
        delay: Duration,
        log: Rc<RefCell<Log>>,
    }
    impl Connector for Net {
        type Conn = FakeConn;
        fn connect(&mut self, addr: SocketAddr, _: Instant) -> Res<FakeConn> {
            self.log.borrow_mut().connected.push(addr);
            Ok(FakeConn {
                peer: self.peer.unwrap_or(addr),
                replies: self.replies.clone(),
                delay: self.delay,
                log: self.log.clone(),
            })
        }
    }
    impl Conn for FakeConn {
        fn peer(&self) -> Res<SocketAddr> {
            Ok(self.peer)
        }
        fn get(self, url: &Url, _: Instant) -> Res<Response> {
            self.log.borrow_mut().sent.push(url.to_string());
            std::thread::sleep(self.delay);
            Ok(self.replies.borrow_mut().pop_front().expect("respuesta"))
        }
    }

    struct World {
        dns: Dns,
        net: Net,
        log: Rc<RefCell<Log>>,
        budget: Duration,
    }
    impl World {
        fn new(names: &[(&'static str, &[&str])], replies: Vec<Response>) -> World {
            let log = Rc::new(RefCell::new(Log::default()));
            let names = names
                .iter()
                .map(|(n, ips)| (*n, ips.iter().map(|i| i.parse().unwrap()).collect()))
                .collect();
            World {
                dns: Dns {
                    names,
                    next: VecDeque::new(),
                    delay: Duration::ZERO,
                    log: log.clone(),
                },
                net: Net {
                    replies: Rc::new(RefCell::new(replies.into())),
                    peer: None,
                    delay: Duration::ZERO,
                    log: log.clone(),
                },
                log,
                budget: Duration::from_secs(30),
            }
        }
        fn fetch(&mut self, url: &str) -> Res<(Url, Vec<u8>)> {
            let deadline = Instant::now() + self.budget;
            fetch(url, &mut self.dns, &mut self.net, deadline).map(|(url, _, body)| (url, body))
        }
        fn connected(&self) -> Vec<String> {
            let log = self.log.borrow();
            log.connected.iter().map(|a| a.to_string()).collect()
        }
    }
    fn ok() -> Response {
        Response {
            status: 200,
            location: None,
            content_type: Some("text/html".into()),
            body: b"hola".to_vec(),
        }
    }
    fn redirect(to: &str) -> Response {
        Response {
            status: 302,
            location: Some(to.into()),
            content_type: None,
            body: Vec::new(),
        }
    }
    fn code(r: Res<(Url, Vec<u8>)>) -> Option<Code> {
        r.err().map(|e| e.code)
    }

    #[test]
    fn validated_address_is_the_one_connected() {
        let mut w = World::new(&[("a.test", &[A, B])], vec![ok()]);
        let (url, body) = w.fetch("https://a.test/x?q=1").unwrap();
        assert_eq!(url.host_str(), Some("a.test"));
        assert_eq!(body, b"hola");
        assert_eq!(w.connected(), [format!("{A}:443")]);
        assert_eq!(w.log.borrow().resolved, ["a.test"]);
    }

    #[test]
    fn one_forbidden_address_rejects_the_whole_answer() {
        for ips in [[A, "10.0.0.1"], ["10.0.0.1", A], [A, "::1"]] {
            let mut w = World::new(&[("a.test", &ips)], vec![ok()]);
            assert_eq!(code(w.fetch("http://a.test/")), Some(Code::Args), "{ips:?}");
            assert!(w.connected().is_empty(), "{ips:?}");
        }
    }

    #[test]
    fn forbidden_url_never_reaches_the_network() {
        for url in [
            "http://127.0.0.1/",
            "http://0x7f.1/",
            "http://2130706433/",
            "http://0177.0.0.1/",
            "http://127.1./",
            "http:/10.0.0.1/",
            "http:\\\\10.0.0.1/",
            "http://1\t0.0.0.1/",
            "http://%31%30.0.0.1/",
            "http://①②⑦。0.0.1/",
            "http://[::ffff:169.254.169.254]/",
            "http://[::1]/",
            "http://a.test:8080/",
            "http://a.test:443/",
            "https://a.test:80/",
            "http://user@a.test/",
            "http://user:clave@a.test/",
            "http://:clave@a.test/",
            "ftp://a.test/",
            "file:///etc/passwd",
            "gopher://a.test/",
            "data:text/html,x",
            "a.test",
            "",
        ] {
            let mut w = World::new(&[("a.test", &[A])], vec![ok()]);
            assert_eq!(code(w.fetch(url)), Some(Code::Args), "{url}");
            assert!(w.connected().is_empty(), "{url}");
            assert!(w.log.borrow().resolved.is_empty(), "{url}");
        }
    }

    #[test]
    fn redirects_are_validated_before_connecting() {
        for to in [
            "http://10.0.0.1/",
            "http://interno.test/",
            "//interno.test/x",
            "http://a.test:8080/",
            "http://user@a.test/",
            "file:///etc/passwd",
        ] {
            let mut w = World::new(
                &[("a.test", &[A]), ("interno.test", &[B, "192.168.1.1"])],
                vec![redirect(to), ok()],
            );
            assert_eq!(code(w.fetch("http://a.test/")), Some(Code::Args), "{to}");
            assert_eq!(w.connected(), [format!("{A}:80")], "{to}");
        }
    }

    #[test]
    fn same_name_is_resolved_and_validated_again_on_each_hop() {
        let mut w = World::new(&[("a.test", &[A])], vec![redirect("/b"), ok()]);
        let (url, _) = w.fetch("http://a.test/a").unwrap();
        assert_eq!(url.path(), "/b");
        assert_eq!(w.log.borrow().resolved, ["a.test", "a.test"]);
        // El nombre ya validado pasa a apuntar a la red interna.
        let mut w = World::new(&[], vec![redirect("/b"), ok()]);
        w.dns.next = [A, "10.0.0.1"].map(|ip| vec![ip.parse().unwrap()]).into();
        assert_eq!(code(w.fetch("http://a.test/a")), Some(Code::Args));
        assert_eq!(w.connected(), [format!("{A}:80")]);
    }

    #[test]
    fn https_never_downgrades() {
        let mut w = World::new(&[("a.test", &[A])], vec![redirect("http://a.test/"), ok()]);
        assert_eq!(code(w.fetch("https://a.test/")), Some(Code::Args));
        assert_eq!(w.connected().len(), 1);
        let mut up = World::new(&[("a.test", &[A])], vec![redirect("https://a.test/"), ok()]);
        assert!(up.fetch("http://a.test/").is_ok());
    }

    #[test]
    fn three_redirects_pass_and_four_do_not() {
        for (n, want) in [(3, None), (4, Some(Code::Limit))] {
            let mut replies: Vec<_> = (0..n).map(|i| redirect(&format!("/{i}"))).collect();
            replies.push(ok());
            let mut w = World::new(&[("a.test", &[A])], replies);
            assert_eq!(code(w.fetch("http://a.test/")), want, "{n}");
            assert_eq!(w.connected().len(), 4);
        }
    }

    #[test]
    fn nothing_is_sent_to_an_unexpected_peer() {
        for peer in ["10.0.0.1:80", "8.8.8.8:80", "93.184.215.14:81"] {
            let mut w = World::new(&[("a.test", &[A])], vec![ok()]);
            w.net.peer = Some(peer.parse().unwrap());
            assert_eq!(code(w.fetch("http://a.test/")), Some(Code::Io), "{peer}");
            assert!(w.log.borrow().sent.is_empty(), "{peer}");
        }
    }

    #[test]
    fn one_deadline_covers_every_stage() {
        let slow = Duration::from_millis(40);
        let mut dns = World::new(&[("a.test", &[A])], vec![ok()]);
        (dns.dns.delay, dns.budget) = (slow, slow / 2);
        assert_eq!(code(dns.fetch("http://a.test/")), Some(Code::Timeout));
        assert!(dns.connected().is_empty());
        // Con una IP literal no hay DNS, pero el plazo vencido también impide conectar.
        let mut literal = World::new(&[], vec![ok()]);
        literal.budget = Duration::ZERO;
        let result = literal.fetch(&format!("http://{A}/"));
        assert_eq!(code(result), Some(Code::Timeout));
        assert!(literal.connected().is_empty());
        // Cada salto cabe por separado en el plazo; la suma no.
        let hops = vec![redirect("/1"), redirect("/2"), redirect("/3"), ok()];
        let mut sum = World::new(&[("a.test", &[A])], hops);
        (sum.net.delay, sum.budget) = (slow, slow * 2);
        assert_eq!(code(sum.fetch("http://a.test/")), Some(Code::Timeout));
        assert!(sum.connected().len() < 4);
    }

    #[test]
    fn bad_answers_are_io_errors() {
        let status = |status, location: Option<&str>| Response {
            status,
            location: location.map(Into::into),
            content_type: None,
            body: b"secreto".to_vec(),
        };
        for reply in [
            status(404, None),
            status(500, None),
            status(204, None),
            status(300, Some("/x")),
            status(304, Some("/x")),
            status(305, Some("/x")),
            status(302, None),
            status(302, Some("http://[::1")),
        ] {
            let mut w = World::new(&[("a.test", &[A])], vec![reply]);
            let e = w.fetch("http://a.test/").unwrap_err();
            assert_eq!(e.code, Code::Io);
            assert!(!format!("{e:?}").contains("secreto"));
        }
        let mut empty = World::new(&[], vec![]);
        assert_eq!(code(empty.fetch("http://nadie.test/")), Some(Code::Io));
    }

    #[test]
    fn errors_do_not_quote_the_url_or_the_server() {
        for (url, replies) in [
            ("http://u:SECRETO@a.test/", vec![]),
            ("http://a.test:81/SECRETO", vec![]),
            ("SECRETO", vec![]),
            ("http://a.test/SECRETO", vec![redirect("ftp://SECRETO/")]),
            ("http://a.test/", vec![redirect("http://[SECRETO")]),
        ] {
            let mut w = World::new(&[("a.test", &[A])], replies);
            let e = w.fetch(url).unwrap_err();
            let text = format!("{} {}", e.msg, e.action).to_lowercase();
            assert!(!text.contains("secreto"), "{text}");
        }
    }

    #[test]
    fn only_utf8_html_and_json_are_read() {
        for (header, kind) in [
            ("text/html", Kind::Html),
            (" TEXT/HTML ; Charset = \"UTF-8\" ; x", Kind::Html),
            ("application/json;charset=us-ascii", Kind::Json),
        ] {
            assert_eq!(kind_of(Some(header)).unwrap(), kind, "{header}");
        }
        for header in [
            "",
            "text/plain",
            "text/html5",
            "application/pdf; text/html",
            "text/html, application/json",
            "text/html; charset=latin1",
            "text/html; charset=utf-8; charset=utf-16",
            "text/html; charset=",
        ] {
            let e = kind_of(Some(header)).unwrap_err();
            assert_eq!(e.code, Code::Unsupported, "{header}");
        }
        assert!(kind_of(None).is_err());
    }

    #[test]
    fn special_ranges_are_not_public() {
        for ip in [
            "0.0.0.0",
            "0.255.255.255",
            "10.0.0.0",
            "10.255.255.255",
            "100.64.0.0",
            "100.100.100.200",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.255",
            "168.63.129.16",
            "169.254.0.0",
            "169.254.169.254",
            "172.16.0.0",
            "172.31.255.255",
            "192.0.0.0",
            "192.0.0.192",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.0.0",
            "192.168.255.255",
            "198.18.0.0",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "239.255.255.255",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::8.8.8.8",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::808:808",
            "100::1",
            "2001::1",
            "2001:1ff::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "2002:808:808::1",
            "3fff::1",
            "3fff:fff::1",
            "4000::1",
            "5f00::1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "1.1.1.1",
            "8.8.8.8",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.0",
            "168.63.129.17",
            "169.253.255.255",
            "169.255.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.0",
            "192.167.255.255",
            "192.169.0.0",
            "198.17.255.255",
            "198.20.0.0",
            "223.255.255.255",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2001:200::1",
            "2001:4860:4860::8888",
            "2003::1",
            "2606:4700:4700::1111",
            "2a00:1450::1",
            "3fff:1000::1",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }
}
