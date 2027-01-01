//! Looking up names, from public servers: the handheld's own list of them is in
//! its storage, which is left alone.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ureq::Error;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;

/// Cloudflare's and Google's.
const SERVERS: [&str; 3] = ["1.1.1.1:53", "8.8.8.8:53", "1.0.0.1:53"];

#[derive(Debug)]
pub struct Names;

impl Resolver for Names {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let host = uri.host().ok_or(Error::HostNotFound)?;
        let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("http") { 80 } else { 443 });
        let mut found = self.empty();
        // An address needs no looking up.
        if host.parse::<Ipv4Addr>().is_ok() {
            (host, port).to_socket_addrs()?.for_each(|a| found.push(a));
            return Ok(found);
        }
        for server in SERVERS {
            match ask(server, host) {
                Ok(addresses) if !addresses.is_empty() => {
                    addresses.into_iter().take(4).for_each(|a| found.push(SocketAddr::from((a, port))));
                    return Ok(found);
                }
                Ok(_) => {}
                Err(e) => eprintln!("{server} didn't look up {host}: {e}"),
            }
        }
        Err(Error::HostNotFound)
    }
}

fn ask(server: &str, host: &str) -> io::Result<Vec<Ipv4Addr>> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.connect(server)?;
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().subsec_nanos() as u16;
    let question = question(id, host).ok_or_else(|| io::Error::other("not a name"))?;
    socket.send(&question)?;
    let mut answer = [0u8; 1500];
    let length = socket.recv(&mut answer)?;
    addresses(&answer[..length], &question).ok_or_else(|| io::Error::other("not an answer"))
}

/// Asks for the IPv4 addresses of a name.
pub(crate) fn question(id: u16, host: &str) -> Option<Vec<u8>> {
    let mut out = id.to_be_bytes().to_vec();
    // One question, and please look further than your own list.
    out.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for part in host.split('.') {
        let length = u8::try_from(part.len()).ok().filter(|n| (1..64).contains(n))?;
        out.push(length);
        out.extend(part.as_bytes());
    }
    out.extend([0, 0, 1, 0, 1]);
    Some(out)
}

/// The addresses in an answer. The connection checks who is really there.
pub(crate) fn addresses(answer: &[u8], question: &[u8]) -> Option<Vec<Ipv4Addr>> {
    // The same number and question must come back, as an answer without an error.
    if answer.len() < question.len()
        || answer[..2] != question[..2]
        || answer[2] & 0x80 == 0
        || answer[3] & 0x0F != 0
        || answer[12..question.len()] != question[12..]
    {
        return None;
    }
    let number = |at: usize| Some(usize::from(u16::from_be_bytes(answer.get(at..at + 2)?.try_into().ok()?)));
    let mut at = question.len();
    let mut found = Vec::new();
    for _ in 0..number(6)? {
        // Its name: parts with a length before each, or a jump to an earlier one.
        loop {
            match *answer.get(at)? {
                0 => {
                    at += 1;
                    break;
                }
                n if n >= 0xC0 => {
                    at += 2;
                    break;
                }
                n => at += 1 + usize::from(n),
            }
        }
        let (kind, length) = (number(at)?, number(at + 8)?);
        let data = answer.get(at + 10..at + 10 + length)?;
        if kind == 1
            && let Ok(address) = <[u8; 4]>::try_from(data)
        {
            found.push(Ipv4Addr::from(address));
        }
        at += 10 + length;
    }
    Some(found)
}
