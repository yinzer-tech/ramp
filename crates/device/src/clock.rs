//! Setting the clock: from the internet, and never behind the card's own files.

use std::io;
use std::net::UdpSocket;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Time servers by number, so that no name has to be looked up: the handheld's
/// list of name servers is in its own storage, which is left alone.
/// These are Cloudflare's and Google's public ones.
const SERVERS: [&str; 3] = ["162.159.200.1:123", "216.239.35.0:123", "216.239.35.4:123"];
/// From 1900, where these servers start counting, to 1970.
const EPOCH: u64 = 2_208_988_800;
/// 2026-01-01. Anything before is not an answer.
const EARLIEST: u64 = 1_767_225_600;

/// The time now, from the first server that answers.
pub fn from_internet() -> io::Result<SystemTime> {
    let mut result = Err(io::Error::other("no time servers"));
    for server in SERVERS {
        result = ask(server);
        if result.is_ok() {
            break;
        }
    }
    result
}

fn ask(server: &str) -> io::Result<SystemTime> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.connect(server)?;
    // Version 4, from a client. Our own number in it must come back.
    let mut question = [0u8; 48];
    question[0] = 0x23;
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    question[40..].copy_from_slice(&nonce.to_be_bytes());
    let asked = std::time::Instant::now();
    socket.send(&question)?;
    let mut answer = [0u8; 48];
    let length = socket.recv(&mut answer)?;
    let time = parse(&answer[..length], nonce).ok_or_else(|| io::Error::other("not a time"))?;
    Ok(time + asked.elapsed() / 2)
}

fn parse(answer: &[u8], nonce: u64) -> Option<SystemTime> {
    // Mode 4 is a server; stratum 0 is one that refuses, over 15 one that is lost.
    if answer.len() < 48 || answer[0] & 7 != 4 || !(1..16).contains(&answer[1]) || answer[24..32] != nonce.to_be_bytes()
    {
        return None;
    }
    let number = |at: usize| u64::from(u32::from_be_bytes(answer[at..at + 4].try_into().expect("four bytes")));
    let mut seconds = number(40);
    // The count starts again in 2036.
    if seconds < EPOCH {
        seconds += 1 << 32;
    }
    let seconds = seconds.checked_sub(EPOCH).filter(|s| *s >= EARLIEST)?;
    Some(UNIX_EPOCH + Duration::new(seconds, ((number(44) * 1_000_000_000) >> 32) as u32))
}

/// Set the running clock, and the one that keeps going while switched off.
#[cfg(target_os = "linux")]
pub fn set(time: SystemTime) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    let since = time.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    let spec = libc::timespec { tv_sec: since.as_secs() as _, tv_nsec: since.subsec_nanos() as _ };
    // SAFETY: only reads the time it is given.
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &spec) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // The chip counts in UTC, in the same nine numbers as `tm`.
    // SAFETY: both only fill in or read what they are given.
    unsafe {
        let mut parts: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&spec.tv_sec, &mut parts);
        let numbers: [libc::c_int; 9] =
            [parts.tm_sec, parts.tm_min, parts.tm_hour, parts.tm_mday, parts.tm_mon, parts.tm_year, 0, 0, 0];
        let chip = std::fs::File::open("/dev/rtc0")?;
        const RTC_SET_TIME: u32 = 0x4024_700a;
        if libc::ioctl(chip.as_raw_fd(), RTC_SET_TIME as _, numbers.as_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// If the clock was lost, go on from when Yinz last wrote to the card. Which of
/// two saves is newer is told by their times, so time must not run backwards.
#[cfg(target_os = "linux")]
pub fn not_behind(card: &std::path::Path) {
    let files = std::fs::read_dir(card.join("Saves/Yinz")).into_iter().flatten().flatten();
    let newest = files.filter_map(|f| f.metadata().ok()?.modified().ok()).max();
    if let Some(newest) = newest
        && newest > SystemTime::now() + Duration::from_secs(60)
    {
        println!("The clock was behind the card");
        if let Err(e) = set(newest) {
            eprintln!("Can't set the clock: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(seconds: u32, nonce: u64) -> [u8; 48] {
        let mut a = [0; 48];
        (a[0], a[1]) = (0x24, 2);
        a[24..32].copy_from_slice(&nonce.to_be_bytes());
        a[40..44].copy_from_slice(&seconds.to_be_bytes());
        a[44] = 0x80;
        a
    }

    #[test]
    fn reads_the_time() {
        let at = |s: u64| Some(UNIX_EPOCH + Duration::from_millis(s * 1000 + 500));
        // 2026-12-31 00:00 UTC, and a day in 2036 after the count starts again.
        assert_eq!(parse(&answer((1_798_675_200 + EPOCH) as u32, 7), 7), at(1_798_675_200));
        assert_eq!(parse(&answer(((2_100_000_000 + EPOCH) & 0xffff_ffff) as u32, 7), 7), at(2_100_000_000));
        // Not ours, too short, refusing, and far too early.
        let good = answer((1_798_675_200 + EPOCH) as u32, 7);
        assert_eq!(parse(&good, 8), None);
        assert_eq!(parse(&good[..47], 7), None);
        let mut refusing = good;
        refusing[1] = 0;
        assert_eq!(parse(&refusing, 7), None);
        assert_eq!(parse(&answer(EPOCH as u32, 7), 7), None);
    }

    #[test]
    fn asks_a_server() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let mut question = [0; 48];
            let (_, from) = server.recv_from(&mut question).unwrap();
            let nonce = u64::from_be_bytes(question[40..].try_into().unwrap());
            server.send_to(&answer((1_798_675_200 + EPOCH) as u32, nonce), from).unwrap();
        });
        let time = ask(&address).unwrap();
        assert_eq!(time.duration_since(UNIX_EPOCH).unwrap().as_secs(), 1_798_675_200);
    }
}
