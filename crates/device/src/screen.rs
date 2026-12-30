//! The screen, through the kernel's display interface (DRM). Two pictures take
//! turns: one is shown while the next is written, so nothing tears.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::Path;

use drm::buffer::{Buffer, DrmFourcc};
use drm::control::{
    Device as ControlDevice, Event, Mode, PageFlipFlags, connector, crtc, dumbbuffer::DumbBuffer, framebuffer,
};

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl drm::Device for Card {}
impl ControlDevice for Card {}

pub struct Screen {
    card: Card,
    connector: connector::Handle,
    crtc: crtc::Handle,
    mode: Mode,
    pictures: [(DumbBuffer, framebuffer::Handle); 2],
    /// The picture to write next.
    next: usize,
    shown: bool,
}

impl Screen {
    pub fn open(path: &Path) -> io::Result<Self> {
        let missing = |what: &str| io::Error::new(io::ErrorKind::NotFound, format!("no {what}"));
        let card = Card(OpenOptions::new().read(true).write(true).open(path)?);
        let resources = card.resource_handles()?;
        let mut connected: Vec<connector::Info> = resources
            .connectors()
            .iter()
            .filter_map(|c| card.get_connector(*c, false).ok())
            .filter(|c| c.state() == connector::State::Connected && !c.modes().is_empty())
            .collect();
        // The built-in screen before a TV.
        connected.sort_by_key(|c| c.interface() != connector::Interface::DSI);
        let screen = connected.first().ok_or_else(|| missing("screen"))?;
        let mode = screen.modes()[0];
        let crtc = screen
            .encoders()
            .iter()
            .filter_map(|e| card.get_encoder(*e).ok())
            .find_map(|e| e.crtc().or_else(|| resources.filter_crtcs(e.possible_crtcs()).first().copied()))
            .ok_or_else(|| missing("display controller"))?;
        let picture = || {
            let size = (u32::from(mode.size().0), u32::from(mode.size().1));
            let buffer = card.create_dumb_buffer(size, DrmFourcc::Xrgb8888, 32)?;
            let handle = card.add_framebuffer(&buffer, 24, 32)?;
            io::Result::Ok((buffer, handle))
        };
        let pictures = [picture()?, picture()?];
        Ok(Self { connector: screen.handle(), crtc, mode, pictures, next: 0, shown: false, card })
    }

    pub fn size(&self) -> (u32, u32) {
        let (width, height) = self.mode.size();
        (width.into(), height.into())
    }

    /// Show a picture: four bytes a pixel, red first. Returns once it is on
    /// the screen, so drawing in a loop keeps pace with it.
    pub fn show(&mut self, rgba: &[u8]) -> io::Result<()> {
        let width = self.size().0 as usize;
        let (buffer, handle) = &mut self.pictures[self.next];
        let pitch = buffer.pitch() as usize;
        {
            let mut map = self.card.map_dumb_buffer(buffer)?;
            for (to, from) in map.as_mut().chunks_exact_mut(pitch).zip(rgba.chunks_exact(width * 4)) {
                for (to, from) in to.as_chunks_mut().0.iter_mut().zip(from.as_chunks().0) {
                    let [red, green, blue, _] = *from;
                    *to = [blue, green, red, 0];
                }
            }
        }
        if self.shown {
            self.card.page_flip(self.crtc, *handle, PageFlipFlags::EVENT, None)?;
            while !self.card.receive_events()?.any(|e| matches!(e, Event::PageFlip(_))) {}
        } else {
            self.card.set_crtc(self.crtc, Some(*handle), (0, 0), &[self.connector], Some(self.mode))?;
            self.shown = true;
        }
        self.next = 1 - self.next;
        Ok(())
    }
}
