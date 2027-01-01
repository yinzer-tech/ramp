//! Send Games: a small web server that a browser on the same Wi-Fi sends files
//! to. It can only add files, only in a console's folder or Bios, and only for
//! someone who can read the code on the handheld's screen.

mod http;
mod place;

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

pub use place::free;

use http::{Reply, Request};
use ui::Console;

const PAGE: &str = include_str!("page.html");
const WRONG_CODES: u32 = 10;
const CONNECTIONS: usize = 8;
/// How long a sender may go quiet.
const QUIET: Duration = Duration::from_secs(20);

/// What the handheld's screen shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// Files that arrived since the server was started.
    pub received: u32,
    /// The file arriving now, and how much of it is there, in percent.
    pub arriving: Option<(String, u8)>,
    /// Too many wrong codes: nothing more is taken.
    pub closed: bool,
}

struct Shared {
    card: PathBuf,
    consoles: Vec<&'static Console>,
    code: String,
    wrong: AtomicU32,
    connections: AtomicUsize,
    stop: AtomicBool,
    progress: Mutex<Progress>,
    active_at: Mutex<Option<Instant>>,
    /// Held while a finished file gets its name, so two can't take the same one.
    naming: Mutex<()>,
}

/// Runs until it is dropped.
pub struct Server {
    shared: Arc<Shared>,
    port: u16,
}

impl Server {
    /// Takes the first of the ports that is free, and games for these consoles.
    pub fn start(card: &Path, ports: &[u16], consoles: Vec<&'static Console>) -> io::Result<Self> {
        let mut listener = Err(io::Error::other("no port given"));
        for port in ports {
            listener = TcpListener::bind(("0.0.0.0", *port));
            if listener.is_ok() {
                break;
            }
        }
        let listener = listener?;
        // So that it can look whether to stop.
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        place::clean(card);
        let shared = Arc::new(Shared {
            card: card.to_owned(),
            consoles,
            code: code()?,
            wrong: AtomicU32::new(0),
            connections: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            progress: Mutex::default(),
            active_at: Mutex::default(),
            naming: Mutex::default(),
        });
        let server = Self { shared: shared.clone(), port };
        thread::spawn(move || {
            while !shared.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => shared.clone().take(stream),
                    Err(_) => sleep(Duration::from_millis(50)),
                }
            }
        });
        Ok(server)
    }

    pub fn code(&self) -> &str {
        &self.shared.code
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn progress(&self) -> Progress {
        lock(&self.shared.progress).clone()
    }

    /// Is a file arriving, or was one until just now?
    pub fn busy(&self) -> bool {
        lock(&self.shared.active_at).is_some_and(|at| at.elapsed() < Duration::from_secs(3))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // A file on its way is given up, and cleaned away by its own thread.
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Six digits nobody can guess.
fn code() -> io::Result<String> {
    let mut random = [0; 8];
    fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    Ok(format!("{:06}", u64::from_ne_bytes(random) % 1_000_000))
}

/// A thread that failed must not take the others with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn there() -> Reply {
    Reply::error(409, "Already on the card")
}

fn failed(e: io::Error) -> Reply {
    eprintln!("Send Games: {e}");
    match e.kind() {
        io::ErrorKind::StorageFull => Reply::error(507, "The card is full"),
        _ => Reply::error(500, "That didn't arrive. Try again"),
    }
}

impl Shared {
    fn take(self: Arc<Self>, stream: TcpStream) {
        struct Count(Arc<Shared>);
        impl Drop for Count {
            fn drop(&mut self) {
                self.0.connections.fetch_sub(1, Ordering::Relaxed);
            }
        }
        if self.connections.fetch_add(1, Ordering::Relaxed) >= CONNECTIONS {
            self.connections.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        let count = Count(self);
        thread::spawn(move || {
            let mut stream = stream;
            let ready = stream
                .set_nonblocking(false)
                .and_then(|()| stream.set_read_timeout(Some(QUIET)))
                .and_then(|()| stream.set_write_timeout(Some(QUIET)));
            if ready.is_err() {
                return;
            }
            let reply = match http::read(&mut stream) {
                Ok(request) => count.0.answer(&request, &mut stream),
                Err(_) => Reply::error(400, "That was not a request"),
            };
            if reply.write(&mut stream).is_err() || stream.shutdown(Shutdown::Write).is_err() {
                return;
            }
            // Hanging up on a browser that is still sending makes it miss the reply.
            let start = Instant::now();
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut rest = [0; 4096];
            while start.elapsed() < Duration::from_secs(3) && matches!(stream.read(&mut rest), Ok(1..)) {}
        });
    }

    fn answer(&self, request: &Request, body: &mut dyn Read) -> Reply {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/") => Reply::page(PAGE.replace("{{consoles}}", &place::options(&self.consoles))),
            ("POST", "/code") => self.check(request).err().unwrap_or(Reply::ok()),
            // Asked before each file, so that a big one isn't sent for nothing.
            ("POST", "/room") => {
                let size = request.value("size").and_then(|s| s.parse().ok());
                self.check(request).and_then(|()| self.room(request, size)).err().unwrap_or(Reply::ok())
            }
            ("POST", "/file") => {
                self.check(request).and_then(|()| self.receive(request, body)).err().unwrap_or(Reply::ok())
            }
            ("GET" | "POST", _) => Reply::error(404, "Nothing here"),
            _ => Reply::error(405, "Not possible"),
        }
    }

    /// The code comes in a header of our own, which other web pages can't send.
    fn check(&self, request: &Request) -> Result<(), Reply> {
        let closed = || Reply::error(403, "Too many wrong codes. Open Send Games again on the handheld");
        if self.wrong.load(Ordering::SeqCst) >= WRONG_CODES {
            return Err(closed());
        }
        if request.header("x-code") == Some(&self.code) {
            return Ok(());
        }
        if self.wrong.fetch_add(1, Ordering::SeqCst) + 1 >= WRONG_CODES {
            lock(&self.progress).closed = true;
            return Err(closed());
        }
        Err(Reply::error(401, "That is not the code on the handheld"))
    }

    /// Where a file goes and its size, if there is room for it.
    fn room(&self, request: &Request, length: Option<u64>) -> Result<(PathBuf, u64), Reply> {
        let value = |name| request.value(name).ok_or_else(|| Reply::error(400, "Something is missing"));
        let length = length.ok_or_else(|| Reply::error(411, "No size given"))?;
        let target = place::find(&self.card, &self.consoles, &value("to")?, &value("name")?)
            .map_err(|why| Reply::error(400, why))?;
        if target.exists() {
            return Err(there());
        }
        // The most a FAT32 card can hold in one file.
        if length > u64::from(u32::MAX) {
            return Err(Reply::error(413, "Too big: a card takes files up to 4 GB"));
        }
        if place::free(&self.card).map_err(failed)? < length + place::SPARE {
            return Err(Reply::error(507, "Not enough space on the card"));
        }
        Ok((target, length))
    }

    fn receive(&self, request: &Request, body: &mut dyn Read) -> Result<(), Reply> {
        let (target, length) = self.room(request, request.length)?;
        fs::create_dir_all(target.parent().expect("a file in a folder")).map_err(failed)?;
        let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let temp = place::Temp::new(&target);
        let result = self.copy(body, length, &temp.0, &name);
        lock(&self.progress).arriving = None;
        result.map_err(failed)?;
        let _naming = lock(&self.naming);
        if target.exists() {
            return Err(there());
        }
        fs::rename(&temp.0, &target).map_err(failed)?;
        lock(&self.progress).received += 1;
        Ok(())
    }

    fn copy(&self, body: &mut dyn Read, length: u64, to: &Path, name: &str) -> io::Result<()> {
        let mut file = fs::File::create_new(to)?;
        let mut block = vec![0; 64 * 1024];
        let mut done = 0;
        while done < length {
            if self.stop.load(Ordering::Relaxed) {
                return Err(io::Error::other("Send Games was closed"));
            }
            let most = block.len().min(usize::try_from(length - done).unwrap_or(usize::MAX));
            let n = body.read(&mut block[..most])?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            file.write_all(&block[..n])?;
            done += n as u64;
            *lock(&self.active_at) = Some(Instant::now());
            lock(&self.progress).arriving = Some((name.to_owned(), (done * 100 / length) as u8));
        }
        file.sync_all()?;
        *lock(&self.active_at) = Some(Instant::now());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
