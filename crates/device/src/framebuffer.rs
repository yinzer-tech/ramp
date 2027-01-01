//! The Minis' and the A30's screen: memory that is shown as it is. The Minis'
//! is mounted upside down, and the A30's on its side.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::{mem, ptr, slice};

const GET_VARIABLE: u32 = 0x4600;
const PUT_VARIABLE: u32 = 0x4601;
const GET_FIXED: u32 = 0x4602;
const PAN: u32 = 0x4606;

#[repr(C)]
#[derive(Clone, Copy)]
struct Variable {
    width: u32,
    height: u32,
    whole_width: u32,
    whole_height: u32,
    x: u32,
    y: u32,
    bits: u32,
    rest: [u32; 33],
}

#[repr(C)]
struct Fixed {
    id: [u8; 16],
    start: libc::c_ulong,
    length: u32,
    kind: [u32; 3],
    steps: [u16; 3],
    line: u32,
    registers: libc::c_ulong,
    rest: [u32; 4],
}

pub struct Framebuffer {
    device: File,
    variable: Variable,
    memory: *mut u8,
    length: usize,
    /// Bytes from one row to the next.
    line: usize,
    /// Two pages take turns, if there is room for two.
    pages: u32,
    page: u32,
}

impl Framebuffer {
    /// `wide` asks for the 752x560 that some have but don't start with.
    pub fn open(path: &Path, wide: bool) -> io::Result<Self> {
        let device = OpenOptions::new().read(true).write(true).open(path)?;
        // SAFETY: both are plain numbers, for which zero is a value.
        let (mut variable, mut fixed): (Variable, Fixed) = unsafe { mem::zeroed() };
        call(&device, GET_VARIABLE, &mut variable)?;
        if wide && variable.width != 752 {
            let mut wider = variable;
            (wider.width, wider.height, wider.whole_width, wider.whole_height) = (752, 560, 752, 1120);
            if let Err(e) = call(&device, PUT_VARIABLE, &mut wider) {
                eprintln!("Staying at {}x{}: {e}", variable.width, variable.height);
            }
            call(&device, GET_VARIABLE, &mut variable)?;
        }
        let mut two = variable;
        (two.whole_height, two.y) = (two.height * 2, 0);
        let _ = call(&device, PUT_VARIABLE, &mut two);
        call(&device, GET_VARIABLE, &mut variable)?;
        call(&device, GET_FIXED, &mut fixed)?;
        let (line, length) = (fixed.line as usize, fixed.length as usize);
        let page = line * variable.height as usize;
        if variable.bits != 32 || line < variable.width as usize * 4 || length < page || page == 0 {
            return Err(io::Error::other(format!("a screen of {} bits a pixel", variable.bits)));
        }
        let pages = if variable.whole_height >= variable.height * 2 && length >= page * 2 { 2 } else { 1 };
        let access = libc::PROT_READ | libc::PROT_WRITE;
        // SAFETY: a new mapping, of the length the driver gave.
        let memory = unsafe { libc::mmap(ptr::null_mut(), length, access, libc::MAP_SHARED, device.as_raw_fd(), 0) };
        if memory == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { device, variable, memory: memory.cast(), length, line, pages, page: 0 })
    }

    pub fn size(&self) -> (u32, u32) {
        let (width, height) = (self.variable.width, self.variable.height);
        (width.max(height), width.min(height))
    }

    pub fn show(&mut self, rgba: &[u8]) -> io::Result<()> {
        self.page = (self.page + 1) % self.pages;
        let size = self.line * self.variable.height as usize;
        // SAFETY: the mapping lasts as long as `self`, and `open` made sure that
        // every page is inside it. Nothing else here refers to it.
        let memory = unsafe { slice::from_raw_parts_mut(self.memory, self.length) };
        let out = &mut memory[self.page as usize * size..][..size];
        let (width, height) = (self.variable.width as usize, self.variable.height as usize);
        if height > width {
            turn_sideways(rgba, out, height, self.line)
        } else {
            turn(rgba, out, width, self.line)
        }
        self.variable.y = self.page * self.variable.height;
        call(&self.device, PAN, &mut self.variable)
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        // SAFETY: mapped in `open`, and nothing refers to it any more.
        unsafe { libc::munmap(self.memory.cast(), self.length) };
    }
}

fn call<T>(device: &File, request: u32, value: &mut T) -> io::Result<()> {
    // SAFETY: each request is only used with the type that the kernel has for it.
    if unsafe { libc::ioctl(device.as_raw_fd(), request as _, value as *mut T) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Copy a picture upside down, from red first to blue first.
fn turn(rgba: &[u8], out: &mut [u8], width: usize, line: usize) {
    let mut row = vec![0u8; width * 4];
    for (from, to) in rgba.chunks_exact(width * 4).zip(out.chunks_exact_mut(line).rev()) {
        for (from, to) in from.as_chunks().0.iter().zip(row.as_chunks_mut().0.iter_mut().rev()) {
            let [red, green, blue, _] = *from;
            *to = [blue, green, red, 255];
        }
        // A row at a time: this memory is slow to reach in small pieces.
        to[..width * 4].copy_from_slice(&row);
    }
}

/// The same, but onto its side: the right edge of the picture, from top to
/// bottom, is the first line.
fn turn_sideways(rgba: &[u8], out: &mut [u8], width: usize, line: usize) {
    let rows: Vec<&[[u8; 4]]> = rgba.chunks_exact(width * 4).map(|row| row.as_chunks().0).collect();
    let mut column = vec![0u8; rows.len() * 4];
    for (x, to) in (0..width).rev().zip(out.chunks_exact_mut(line)) {
        for (row, to) in rows.iter().zip(column.as_chunks_mut().0) {
            let [red, green, blue, _] = row[x];
            *to = [blue, green, red, 255];
        }
        to[..column.len()].copy_from_slice(&column);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upside_down_and_blue_first() {
        let picture = [[1, 2, 3, 0], [4, 5, 6, 0], [7, 8, 9, 0], [10, 11, 12, 0]].concat();
        let mut out = [0u8; 24];
        turn(&picture, &mut out, 2, 12);
        assert_eq!(out[..8], [12, 11, 10, 255, 9, 8, 7, 255]);
        assert_eq!(out[12..20], [6, 5, 4, 255, 3, 2, 1, 255]);
    }

    #[test]
    fn on_its_side() {
        // Three wide and two high: a b c, d e f.
        let picture: Vec<u8> = (1..=6).flat_map(|n| [0, 0, n, 0]).collect();
        let mut out = [0u8; 8 * 3];
        turn_sideways(&picture, &mut out, 3, 8);
        let seen: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(seen, [3, 6, 2, 5, 1, 4]);
    }

    #[test]
    fn as_the_kernel_lays_it_out() {
        assert_eq!(size_of::<Variable>(), 160);
        assert_eq!(size_of::<Fixed>(), if cfg!(target_pointer_width = "64") { 80 } else { 68 });
    }
}
