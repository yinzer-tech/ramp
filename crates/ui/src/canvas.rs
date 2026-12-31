//! Drawing. Everything is laid out on a screen 480 units high and scaled to
//! the real one, so 640x480 and 752x560 share one layout.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont, point};
use resvg::tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, PremultipliedColorU8, Rect, Stroke,
    Transform,
};
use resvg::usvg;

const INTER: &[u8] = include_bytes!("../../../assets/Inter.ttf");
/// Japanese and Chinese, which Inter lacks.
const FALLBACK: &[u8] = include_bytes!("../../../assets/DroidSansFallbackFull.ttf");
const ICONS: &str = include_str!("../../../assets/icons.txt");
const MARK: &str = include_str!("../../../assets/mark.svg");

/// Capital letters are this much of the font size.
const CAPS: f32 = 0.727;

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One drawn character: how opaque each pixel is, and where it sits.
struct Glyph {
    x: i32,
    y: i32,
    width: usize,
    coverage: Vec<u8>,
}

pub struct Canvas {
    pub pixmap: Pixmap,
    /// Width in layout units: 640 or a little more. The height is always 480.
    pub width: f32,
    /// Set when the last frame had text that slides, so it needs another.
    pub moving: bool,
    scale: f32,
    fonts: [FontRef<'static>; 2],
    /// By font, glyph, size in pixels (as bits) and quarter-pixel position.
    glyphs: HashMap<(usize, GlyphId, u32, u8), Option<Glyph>>,
    svgs: HashMap<(String, u32), Pixmap>,
    art: Option<(PathBuf, [u32; 2], Option<Pixmap>)>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let scale = height as f32 / 480.0;
        Self {
            pixmap: Pixmap::new(width, height).expect("a screen has a size"),
            width: width as f32 / scale,
            moving: false,
            scale,
            fonts: [INTER, FALLBACK].map(|f| FontRef::try_from_slice(f).expect("built-in font")),
            glyphs: HashMap::new(),
            svgs: HashMap::new(),
            art: None,
        }
    }

    pub fn clear(&mut self, color: Color) {
        self.pixmap.fill(color);
        self.moving = false;
    }

    /// A filled box. Its edges land on whole pixels.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let px = |v: f32| (v * self.scale).round();
        let (left, top) = (px(x), px(y));
        let (right, bottom) = (px(x + w).max(left + 1.0), px(y + h).max(top + 1.0));
        if let Some(rect) = Rect::from_ltrb(left, top, right, bottom) {
            let mut paint = Paint::default();
            paint.set_color(color);
            self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    /// A filled box with round corners, and an outline if `outline` is given.
    pub fn panel(&mut self, [x, y, w, h]: [f32; 4], radius: f32, color: Color, outline: Option<Color>) {
        let k = radius * 0.5523; // Bezier handle length for a quarter circle
        let (r, b) = (x + w, y + h);
        let mut p = PathBuilder::new();
        p.move_to(x + radius, y);
        p.line_to(r - radius, y);
        p.cubic_to(r - radius + k, y, r, y + radius - k, r, y + radius);
        p.line_to(r, b - radius);
        p.cubic_to(r, b - radius + k, r - radius + k, b, r - radius, b);
        p.line_to(x + radius, b);
        p.cubic_to(x + radius - k, b, x, b - radius + k, x, b - radius);
        p.line_to(x, y + radius);
        p.cubic_to(x, y + radius - k, x + radius - k, y, x + radius, y);
        p.close();
        let path = p.finish().expect("a closed box");
        let at = Transform::from_scale(self.scale, self.scale);
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color(color);
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, at, None);
        if let Some(color) = outline {
            paint.set_color(color);
            self.pixmap.stroke_path(&path, &paint, &Stroke { width: 3.0, ..Stroke::default() }, at, None);
        }
    }

    /// A drawing from icons.txt, centred on (cx, cy). `stroke` is its line
    /// width on the 48-unit grid the icons are drawn on.
    pub fn icon(&mut self, name: &str, color: Color, cx: f32, cy: f32, size: f32, stroke: f32) {
        let color = css(color);
        let body = icon(name).replace("class=\"f\"", &format!("fill=\"{color}\" stroke=\"none\""));
        let body = format!(
            "<g fill=\"none\" stroke=\"{color}\" stroke-width=\"{stroke}\" stroke-linecap=\"round\" \
             stroke-linejoin=\"round\">{body}</g>"
        );
        self.svg("0 0 48 48", &body, cx - size / 2.0, cy - size / 2.0, size);
    }

    /// The bridge, the only thing drawn in gold.
    pub fn bridge(&mut self, gold: Color, cx: f32, cy: f32, width: f32) {
        let start = MARK.find("<g id=\"mark\"").expect("mark.svg has the mark");
        let end = start + MARK[start..].find("</g>").expect("mark.svg closes the mark") + 4;
        let body = MARK[start..end].replace("{{mark}}", &css(gold));
        self.svg("10 46 160 122", &body, cx - width / 2.0, cy - width * 61.0 / 160.0, width);
    }

    /// Draw SVG shapes with their top left corner at (x, y). The result is
    /// kept, because the same few pieces are drawn on every frame.
    pub fn svg(&mut self, view_box: &str, body: &str, x: f32, y: f32, width: f32) {
        let px = (width * self.scale).round().max(1.0) as u32;
        let key = (body.to_owned(), px);
        if !self.svgs.contains_key(&key) {
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{view_box}\">{body}</svg>");
            let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
                .expect("built-in drawing");
            let zoom = px as f32 / tree.size().width();
            let height = (tree.size().height() * zoom).ceil() as u32;
            let mut out = Pixmap::new(px, height).expect("a drawing has a size");
            resvg::render(&tree, Transform::from_scale(zoom, zoom), &mut out.as_mut());
            self.svgs.insert(key.clone(), out);
        }
        let (left, top) = ((x * self.scale).round() as i32, (y * self.scale).round() as i32);
        let drawing = &self.svgs[&key];
        self.pixmap.draw_pixmap(left, top, drawing.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    /// A picture from the card, fitted into a box and centred in it. False if
    /// it can't be read.
    pub fn art(&mut self, path: &Path, [x, y, w, h]: [f32; 4]) -> bool {
        let px = [w, h].map(|v| (v * self.scale).round() as u32);
        if self.art.as_ref().is_none_or(|(p, s, _)| p != path || *s != px) {
            self.art = Some((path.to_owned(), px, load_art(path, px)));
        }
        let Some((_, _, Some(art))) = &self.art else { return false };
        let left = (x * self.scale).round() as i32 + (px[0] - art.width()) as i32 / 2;
        let top = (y * self.scale).round() as i32 + (px[1] - art.height()) as i32 / 2;
        let paint = PixmapPaint { quality: FilterQuality::Nearest, ..PixmapPaint::default() };
        self.pixmap.draw_pixmap(left, top, art.as_ref(), &paint, Transform::identity(), None);
        true
    }

    fn glyph(&self, c: char) -> (usize, GlyphId) {
        let id = self.fonts[0].glyph_id(c);
        if id.0 == 0 {
            let other = self.fonts[1].glyph_id(c);
            if other.0 != 0 {
                return (1, other);
            }
        }
        (0, id)
    }

    /// ab_glyph sizes a font by its line height; everything here uses the em.
    fn px_scale(&self, font: usize, size: f32) -> PxScale {
        let f = &self.fonts[font];
        PxScale::from(size * self.scale * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0))
    }

    /// Width of a line of text in layout units.
    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let mut last = None;
        let mut width = 0.0;
        for c in text.chars() {
            let (font, id) = self.glyph(c);
            let f = self.fonts[font].as_scaled(self.px_scale(font, size));
            if let Some((prev_font, prev)) = last
                && prev_font == font
            {
                width += f.kern(prev, id);
            }
            width += f.h_advance(id);
            last = Some((font, id));
        }
        width / self.scale
    }

    /// One line of text, its capitals centred on `cy`.
    pub fn text(&mut self, text: &str, x: f32, cy: f32, size: f32, color: Color, align: Align) {
        let x = match align {
            Align::Left => x,
            Align::Center => x - self.measure(text, size) / 2.0,
            Align::Right => x - self.measure(text, size),
        };
        self.line(text, x, cy, size, color, 0.0, self.width);
    }

    /// Text that must fit in `width`. Too long: it ends in "…", or slides
    /// sideways if `ms` (time since it was selected) is given.
    pub fn text_in(&mut self, text: &str, x: f32, cy: f32, size: f32, color: Color, width: f32, ms: Option<u64>) {
        let full = self.measure(text, size);
        if full <= width {
            return self.line(text, x, cy, size, color, x, x + width);
        }
        if let Some(ms) = ms {
            self.moving = true;
            const GAP: f32 = 60.0;
            const REST_MS: u64 = 1000;
            const SPEED: f32 = 0.05; // units per ms
            let lap = REST_MS + ((full + GAP) / SPEED) as u64;
            let shift = (ms % lap).saturating_sub(REST_MS) as f32 * SPEED;
            self.line(text, x - shift, cy, size, color, x, x + width);
            return self.line(text, x - shift + full + GAP, cy, size, color, x, x + width);
        }
        let room = width - self.measure("…", size);
        let mut short = String::new();
        let mut used = 0.0;
        for c in text.chars() {
            used += self.measure(c.encode_utf8(&mut [0; 4]), size);
            if used > room {
                break;
            }
            short.push(c);
        }
        let short = format!("{}…", short.trim_end());
        self.line(&short, x, cy, size, color, x, x + width);
    }

    /// Draw text, leaving out every pixel outside `from..to`.
    fn line(&mut self, text: &str, x: f32, cy: f32, size: f32, color: Color, from: f32, to: f32) {
        let baseline = ((cy + size * CAPS / 2.0) * self.scale).round() as i32;
        let from = ((from * self.scale).round() as i32).max(0);
        let to = ((to * self.scale).round() as i32).min(self.pixmap.width() as i32);
        let color = color.to_color_u8();
        let mut pen = x * self.scale;
        let mut last = None;
        for c in text.chars() {
            let (font, id) = self.glyph(c);
            let px = self.px_scale(font, size);
            let f = self.fonts[font].as_scaled(px);
            if let Some((prev_font, prev)) = last
                && prev_font == font
            {
                pen += f.kern(prev, id);
            }
            last = Some((font, id));
            let advance = f.h_advance(id);
            let quarter = (pen.rem_euclid(1.0) * 4.0) as u8;
            let left = pen.floor() as i32;
            pen += advance;
            if left + advance.ceil() as i32 + 2 < from || left > to {
                continue;
            }
            let fonts = &self.fonts;
            let glyph = self.glyphs.entry((font, id, px.x.to_bits(), quarter)).or_insert_with(|| {
                let glyph = id.with_scale_and_position(px, point(f32::from(quarter) / 4.0, 0.0));
                let outline = fonts[font].outline_glyph(glyph)?;
                let b = outline.px_bounds();
                let (width, height) = (b.width() as usize, b.height() as usize);
                let mut coverage = vec![0; width * height];
                outline.draw(|x, y, c| coverage[y as usize * width + x as usize] = (c.min(1.0) * 255.0) as u8);
                Some(Glyph { x: b.min.x as i32, y: b.min.y as i32, width, coverage })
            });
            let Some(glyph) = glyph else { continue };
            let (screen_w, screen_h) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
            let pixels = self.pixmap.pixels_mut();
            for (n, &a) in glyph.coverage.iter().enumerate() {
                let x = left + glyph.x + (n % glyph.width) as i32;
                let y = baseline + glyph.y + (n / glyph.width) as i32;
                if a == 0 || x < from || x >= to || y < 0 || y >= screen_h {
                    continue;
                }
                let under = &mut pixels[(y * screen_w + x) as usize];
                let mix = |over: u8, under: u8| {
                    ((u32::from(over) * u32::from(a) + u32::from(under) * (255 - u32::from(a)) + 127) / 255) as u8
                };
                // The screen is always opaque, so premultiplied and plain are the same.
                *under = PremultipliedColorU8::from_rgba(
                    mix(color.red(), under.red()),
                    mix(color.green(), under.green()),
                    mix(color.blue(), under.blue()),
                    255,
                )
                .expect("opaque");
            }
        }
    }
}

fn css(c: Color) -> String {
    let c = c.to_color_u8();
    format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue())
}

/// The SVG body of a drawing in icons.txt.
fn icon(name: &str) -> &'static str {
    ICONS
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('|'))
        .find(|(n, _)| n.trim() == name)
        .map(|(_, body)| body.trim())
        .unwrap_or_else(|| panic!("no drawing called {name}"))
}

fn load_art(path: &Path, [width, height]: [u32; 2]) -> Option<Pixmap> {
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    // The Mini has 128 MB of memory for everything.
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(24 << 20);
    reader.limits(limits);
    let art = reader.decode().ok()?;
    let art = art.resize(width, height, image::imageops::FilterType::Triangle).into_rgba8();
    let mut out = Pixmap::new(art.width(), art.height())?;
    for (to, from) in out.pixels_mut().iter_mut().zip(art.pixels()) {
        let [r, g, b, a] = from.0;
        *to = resvg::tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_renders() {
        let mut canvas = Canvas::new(640, 480);
        for line in ICONS.lines().filter(|l| !l.starts_with('#') && l.contains('|')) {
            let name = line.split('|').next().unwrap().trim();
            canvas.clear(Color::BLACK);
            canvas.icon(name, Color::WHITE, 100.0, 100.0, 48.0, 2.6);
            assert!(canvas.pixmap.pixels().iter().any(|p| p.red() > 200), "{name} is blank");
        }
    }

    #[test]
    fn long_text_stays_in_its_box() {
        let mut canvas = Canvas::new(752, 560);
        for ms in [None, Some(0), Some(5000), Some(20_000)] {
            canvas.clear(Color::BLACK);
            canvas.text_in(&"Wide words ".repeat(20), 100.0, 100.0, 22.0, Color::WHITE, 200.0, ms);
            let (from, to) = ((100.0 * canvas.scale).round() as usize, (300.0 * canvas.scale).round() as usize);
            let lit: Vec<usize> =
                canvas.pixmap.pixels().iter().enumerate().filter(|(_, p)| p.red() > 0).map(|(n, _)| n % 752).collect();
            assert!(!lit.is_empty() && lit.iter().all(|x| (from..to).contains(x)), "{ms:?}");
        }
    }

    #[test]
    fn unreadable_art_is_skipped() {
        let mut canvas = Canvas::new(640, 480);
        assert!(!canvas.art(Path::new("/nowhere.png"), [0.0, 0.0, 100.0, 100.0]));
    }
}
