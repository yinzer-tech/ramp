//! As much of HTTP as one page and its uploads need.

use std::io::{self, Read, Write};

/// Browsers send a few hundred bytes.
const MOST: usize = 16 * 1024;

pub struct Request {
    pub method: String,
    pub path: String,
    query: String,
    headers: Vec<(String, String)>,
    /// How many bytes follow, if it says.
    pub length: Option<u64>,
}

impl Request {
    /// A header by its name in small letters.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// A value after the "?" in the address.
    pub fn value(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|pair| {
            let (n, value) = pair.split_once('=')?;
            (n == name).then(|| decode(value))?
        })
    }
}

/// Read up to the empty line, and not a byte further: the file starts there.
pub fn read(from: &mut impl Read) -> io::Result<Request> {
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= MOST {
            return Err(bad());
        }
        from.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).map_err(|_| bad())?;
    let mut lines = head.lines();
    let mut first = lines.next().ok_or_else(bad)?.split(' ');
    let (Some(method), Some(target), Some(_)) = (first.next(), first.next(), first.next()) else { return Err(bad()) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let mut request = Request { method: method.into(), path: path.into(), query: query.into(), headers, length: None };
    if let Some(length) = request.header("content-length") {
        request.length = Some(length.parse().map_err(|_| bad())?);
    }
    Ok(request)
}

/// "%20" and the like back into text.
fn decode(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&first, more)) = rest.split_first() {
        rest = more;
        if first == b'%' {
            let hex = std::str::from_utf8(rest.get(..2)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &rest[2..];
        } else {
            out.push(first);
        }
    }
    String::from_utf8(out).ok()
}

pub struct Reply {
    status: u16,
    kind: &'static str,
    body: String,
}

impl Reply {
    pub fn page(body: String) -> Self {
        Self { status: 200, kind: "text/html", body }
    }

    pub fn ok() -> Self {
        Self { status: 200, kind: "text/plain", body: "ok".into() }
    }

    pub fn error(status: u16, why: &str) -> Self {
        Self { status, kind: "text/plain", body: why.into() }
    }

    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        let head = format!(
            "HTTP/1.1 {} -\r\nContent-Type: {}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\
             Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
             Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; \
             connect-src 'self'\r\n\r\n",
            self.status,
            self.kind,
            self.body.len()
        );
        to.write_all(head.as_bytes())?;
        to.write_all(self.body.as_bytes())?;
        to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_request_and_nothing_after_it() {
        let mut from = &b"POST /file?to=GB&name=Caf%C3%A9%20%26%20a+b.gb HTTP/1.1\r\nHost: x\r\nX-Code:  12\r\n\
            Content-Length: 4\r\n\r\ngame"[..];
        let request = read(&mut from).unwrap();
        assert_eq!((request.method.as_str(), request.path.as_str(), request.length), ("POST", "/file", Some(4)));
        assert_eq!(request.value("name").unwrap(), "Café & a+b.gb");
        assert_eq!((request.value("to").as_deref(), request.value("other")), (Some("GB"), None));
        assert_eq!(request.header("x-code"), Some("12"));
        assert_eq!(from, b"game");
    }

    #[test]
    fn refuses_nonsense() {
        let long = vec![b'a'; MOST * 2];
        for bad in [&b"hello\r\n\r\n"[..], b"GET / HTTP/1.1\r\n", b"P / 1\r\nContent-Length: -1\r\n\r\n", &long] {
            assert!(read(&mut &*bad).is_err());
        }
        for bad in ["%", "%f", "%zz", "%ff"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
