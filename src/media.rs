//! Pictures, animated GIF/WebP, numbered frames and sprite sheets.
use crate::ini::Ini;
use crate::scene::{Input, Rect, Scene, Tick};
use image::codecs::{gif::GifDecoder, webp::WebPDecoder};
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, Frames, ImageDecoder, ImageReader, Limits, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FOREVER: Duration = Duration::from_secs(3600);
/// Numbered frames are kept decoded up to this many bytes, otherwise read from disk each time.
const CACHE_LIMIT: u64 = 128 << 20;
/// Pictures this narrow are treated as pixel art unless wall.ini says otherwise.
const PIXEL_WIDTH: u32 = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Cover,
    Contain,
    Stretch,
    Center,
}

/// `whole` keeps pixel art on whole-number scales so every pixel stays square.
pub fn place(fit: Fit, (w, h): (u32, u32), (sw, sh): (i32, i32), whole: bool) -> Rect {
    let (kx, ky) = (sw as f32 / w as f32, sh as f32 / h as f32);
    let k = match fit {
        Fit::Stretch => return Rect { x: 0, y: 0, w: sw, h: sh },
        Fit::Center => 1.0,
        Fit::Cover if whole => (kx.max(ky) - 0.001).ceil().max(1.0),
        Fit::Cover => kx.max(ky),
        Fit::Contain if whole && kx.min(ky) >= 1.0 => kx.min(ky).floor(),
        Fit::Contain => kx.min(ky),
    };
    let size = |v: u32| ((v as f32 * k).round() as i32).max(1);
    let (dw, dh) = (size(w), size(h));
    Rect { x: (sw - dw) / 2, y: (sh - dh) / 2, w: dw, h: dh }
}

/// How something of a given size goes on screen, from the wallpaper's settings.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub dest: Rect,
    pub smooth: bool,
    pub background: u32,
}

pub fn look(ini: &Ini, size: (u32, u32), screen: (i32, i32)) -> Look {
    let smooth = match ini.get("scale") {
        Some("pixel") => false,
        Some("smooth") => true,
        _ => size.0 > PIXEL_WIDTH,
    };
    let fit = match ini.get("fit") {
        Some("contain") => Fit::Contain,
        Some("stretch") => Fit::Stretch,
        Some("center") => Fit::Center,
        _ => Fit::Cover,
    };
    let [r, g, b] = ini.rgb("background").unwrap_or([0, 0, 0]).map(u32::from);
    Look { dest: place(fit, size, screen, !smooth), smooth, background: r << 16 | g << 8 | b }
}

fn limits() -> Limits {
    let mut l = Limits::default();
    l.max_image_width = Some(16384);
    l.max_image_height = Some(16384);
    l.max_alloc = Some(512 << 20);
    l
}

pub fn oops(p: &Path, e: impl std::fmt::Display) -> String {
    let p = p.display().to_string();
    format!("{}: {e}", p.trim_start_matches(r"\\?\"))
}

fn read_still(p: &Path) -> Result<RgbaImage, String> {
    let mut r = ImageReader::open(p)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| oops(p, e))?;
    r.limits(limits());
    Ok(r.decode().map_err(|e| oops(p, e))?.into_rgba8())
}

/// None when the file is not an animation.
fn open_animation(p: &Path) -> Result<Option<Frames<'static>>, String> {
    let kind = ImageReader::open(p)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| oops(p, e))?
        .format();
    let file = BufReader::new(File::open(p).map_err(|e| oops(p, e))?);
    match kind {
        Some(image::ImageFormat::Gif) => {
            let mut d = GifDecoder::new(file).map_err(|e| oops(p, e))?;
            d.set_limits(limits()).map_err(|e| oops(p, e))?;
            Ok(Some(d.into_frames()))
        }
        Some(image::ImageFormat::WebP) => {
            let mut d = WebPDecoder::new(file).map_err(|e| oops(p, e))?;
            d.set_limits(limits()).map_err(|e| oops(p, e))?;
            Ok(d.has_animation().then(|| d.into_frames()))
        }
        _ => Ok(None),
    }
}

enum Source {
    Still(RgbaImage),
    /// Decoded while playing, so a long GIF does not eat memory.
    Anim { path: PathBuf, frames: Frames<'static>, played: usize },
    Files { paths: Vec<PathBuf>, cache: Option<Vec<RgbaImage>>, i: usize, wait: Duration },
    Sheet { img: RgbaImage, cols: u32, count: u32, i: u32, wait: Duration },
}

pub struct Media {
    source: Source,
    /// First animation frame, already decoded to learn the size.
    first: Option<(RgbaImage, Duration)>,
    size: (u32, u32),
    look: Look,
    done: bool,
}

/// GIFs that ask for 0–10 ms get 100 ms, same as browsers.
fn frame_wait(f: &image::Frame) -> Duration {
    let (n, d) = f.delay().numer_denom_ms();
    let ms = n as f32 / d.max(1) as f32;
    Duration::from_millis(if ms <= 10.0 { 100 } else { ms as u64 })
}

fn next_frame(frames: &mut Frames<'static>) -> Option<(RgbaImage, Duration)> {
    let f = frames.next()?.ok()?; // a damaged tail just ends the loop early
    let wait = frame_wait(&f);
    Some((f.into_buffer(), wait))
}

impl Media {
    /// A single picture or animation.
    pub fn file(path: &Path, ini: &Ini, screen: (i32, i32)) -> Result<Media, String> {
        if let Some(mut frames) = open_animation(path)? {
            let first = next_frame(&mut frames).ok_or_else(|| oops(path, "no readable frame"))?;
            let size = first.0.dimensions();
            let source = Source::Anim { path: path.to_path_buf(), frames, played: 1 };
            return Ok(Media::new(source, Some(first), size, ini, screen));
        }
        let img = read_still(path)?;
        let size = img.dimensions();
        let mut m = Media::new(Source::Still(img), None, size, ini, screen);
        // A still picture is scaled once, properly, then shown 1:1.
        if m.look.smooth {
            let (w, h) = (m.look.dest.w as u32, m.look.dest.h as u32);
            if let Source::Still(img) = &mut m.source {
                if img.dimensions() != (w, h) {
                    *img = imageops::resize(img, w, h, FilterType::CatmullRom);
                }
            }
            m.size = (w, h);
        }
        Ok(m)
    }

    /// Numbered pictures, played in the order given.
    pub fn files(paths: Vec<PathBuf>, ini: &Ini, screen: (i32, i32)) -> Result<Media, String> {
        let first = read_still(paths.first().ok_or("no pictures in this folder")?)?;
        let size = first.dimensions();
        let total = size.0 as u64 * size.1 as u64 * 4 * paths.len() as u64;
        let cache = if total <= CACHE_LIMIT {
            Some(paths.iter().map(|p| read_still(p)).collect::<Result<Vec<_>, _>>()?)
        } else {
            None
        };
        let source = Source::Files { paths, cache, i: 0, wait: fps_wait(ini) };
        Ok(Media::new(source, None, size, ini, screen))
    }

    /// One picture holding a grid of frames, left to right, top to bottom.
    pub fn sheet(path: &Path, ini: &Ini, screen: (i32, i32)) -> Result<Media, String> {
        let img = read_still(path)?;
        let cols = ini.num("cols", 1.0, 1.0, 1024.0) as u32;
        let rows = ini.num("rows", 1.0, 1.0, 1024.0) as u32;
        let size = (img.width() / cols, img.height() / rows);
        if size.0 == 0 || size.1 == 0 {
            return Err(oops(path, "cols/rows do not fit this picture"));
        }
        let count = ini.num("count", (cols * rows) as f32, 1.0, (cols * rows) as f32) as u32;
        let source = Source::Sheet { img, cols, count, i: 0, wait: fps_wait(ini) };
        Ok(Media::new(source, None, size, ini, screen))
    }

    fn new(
        source: Source,
        first: Option<(RgbaImage, Duration)>,
        size: (u32, u32),
        ini: &Ini,
        screen: (i32, i32),
    ) -> Media {
        Media { source, first, size, look: look(ini, size, screen), done: false }
    }
}

fn fps_wait(ini: &Ini) -> Duration {
    Duration::from_secs_f32(1.0 / ini.num("fps", 8.0, 0.1, 60.0))
}

/// Copy the `size` area of `img` starting at `at`, blending transparency over `bg`.
fn blit(img: &RgbaImage, at: (u32, u32), size: (u32, u32), bg: u32, out: &mut [u32]) {
    let raw = img.as_raw();
    for y in 0..size.1 {
        let row = &mut out[(y * size.0) as usize..][..size.0 as usize];
        let sy = y + at.1;
        if sy >= img.height() || at.0 >= img.width() {
            row.fill(bg);
            continue;
        }
        let n = size.0.min(img.width() - at.0) as usize;
        let from = (sy as usize * img.width() as usize + at.0 as usize) * 4;
        for (o, p) in row.iter_mut().zip(raw[from..from + n * 4].chunks_exact(4)) {
            let a = p[3] as u32;
            let mix = |i: usize| (p[i] as u32 * a + (bg >> (16 - 8 * i) & 255) * (255 - a) + 127) / 255;
            *o = mix(0) << 16 | mix(1) << 8 | mix(2);
        }
        row[n..].fill(bg);
    }
}

impl Scene for Media {
    fn size(&self) -> (usize, usize) {
        (self.size.0 as usize, self.size.1 as usize)
    }
    fn dest(&self) -> Rect {
        self.look.dest
    }
    fn smooth(&self) -> bool {
        self.look.smooth
    }
    fn background(&self) -> u32 {
        self.look.background
    }

    fn frame(&mut self, _: &Input, out: &mut [u32]) -> Tick {
        let idle = Tick { changed: false, wait: FOREVER };
        if self.done {
            return idle;
        }
        let (size, bg) = (self.size, self.look.background);
        let wait = match &mut self.source {
            Source::Still(img) => {
                blit(img, (0, 0), size, bg, out);
                self.done = true;
                FOREVER
            }
            Source::Anim { path, frames, played } => {
                let next = self.first.take().or_else(|| {
                    if let Some(f) = next_frame(frames) {
                        *played += 1;
                        return Some(f);
                    }
                    if *played <= 1 {
                        return None; // only one frame: leave it on screen
                    }
                    *frames = open_animation(path).ok()??;
                    *played = 1;
                    next_frame(frames)
                });
                let Some((img, wait)) = next else {
                    self.done = true;
                    return idle;
                };
                blit(&img, (0, 0), size, bg, out);
                wait
            }
            Source::Files { paths, cache, i, wait } => {
                let at = *i;
                *i = (at + 1) % paths.len();
                match cache {
                    Some(c) => blit(&c[at], (0, 0), size, bg, out),
                    None => match read_still(&paths[at]) {
                        Ok(img) => blit(&img, (0, 0), size, bg, out),
                        Err(_) => return Tick { changed: false, wait: *wait },
                    },
                }
                *wait
            }
            Source::Sheet { img, cols, count, i, wait } => {
                let at = (*i % *cols * size.0, *i / *cols * size.1);
                *i = (*i + 1) % *count;
                blit(img, at, size, bg, out);
                *wait
            }
        };
        Tick { changed: true, wait }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, Rgba};

    const NO_INPUT: Input = Input { ms: 0.0, mouse: (0.0, 0.0), clicked: false, late: Duration::ZERO };

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("meowpaper-media-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }
    fn solid(w: u32, h: u32, c: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba(c))
    }
    fn play(m: &mut Media, n: usize) -> Vec<(u32, bool)> {
        let (w, h) = m.size();
        let mut px = vec![0; w * h];
        (0..n).map(|_| { let t = m.frame(&NO_INPUT, &mut px); (px[0], t.changed) }).collect()
    }

    #[test]
    fn placing() {
        let s = (1280, 800);
        assert_eq!(place(Fit::Cover, (240, 135), s, true), Rect { x: -80, y: -5, w: 1440, h: 810 });
        assert_eq!(place(Fit::Contain, (240, 135), s, true), Rect { x: 40, y: 62, w: 1200, h: 675 });
        assert_eq!(place(Fit::Cover, (2560, 1600), s, false), Rect { x: 0, y: 0, w: 1280, h: 800 });
        assert_eq!(place(Fit::Contain, (4000, 100), s, true).w, 1280);
        assert_eq!(place(Fit::Cover, (320, 200), s, true).w, 1280);
    }

    #[test]
    fn still_is_scaled_once_and_blended() {
        let p = tmp("still.png");
        solid(800, 500, [255, 255, 255, 0]).save(&p).unwrap();
        let mut m = Media::file(&p, &Ini::parse("background=#102030"), (400, 250)).unwrap();
        assert_eq!(m.size(), (400, 250));
        assert_eq!(play(&mut m, 2), [(0x102030, true), (0x102030, false)]);
    }

    #[test]
    fn gif_loops() {
        let p = tmp("a.gif");
        {
            let mut e = image::codecs::gif::GifEncoder::new(File::create(&p).unwrap());
            for c in [[255, 0, 0, 255], [0, 0, 255, 255]] {
                let d = Delay::from_numer_denom_ms(50, 1);
                e.encode_frame(Frame::from_parts(solid(8, 8, c), 0, 0, d)).unwrap();
            }
        }
        let mut m = Media::file(&p, &Ini::default(), (80, 80)).unwrap();
        let got: Vec<u32> = play(&mut m, 5).iter().map(|f| f.0).collect();
        assert_eq!(got, [0xff0000, 0x0000ff, 0xff0000, 0x0000ff, 0xff0000]);
    }

    #[test]
    fn sheet_steps_through_cells() {
        let p = tmp("sheet.png");
        let mut img = solid(4, 4, [0, 0, 0, 255]);
        for (i, (x, y)) in [(0, 0), (2, 0), (0, 2)].into_iter().enumerate() {
            img.put_pixel(x, y, Rgba([i as u8 + 1, 0, 0, 255]));
        }
        img.save(&p).unwrap();
        let ini = Ini::parse("cols=2\nrows=2\ncount=3");
        let mut m = Media::sheet(&p, &ini, (20, 20)).unwrap();
        let got: Vec<u32> = play(&mut m, 4).iter().map(|f| f.0 >> 16).collect();
        assert_eq!(got, [1, 2, 3, 1]);
        assert!(Media::sheet(&p, &Ini::parse("cols=9"), (20, 20)).is_err());
    }

    #[test]
    fn frames_of_other_sizes_and_garbage() {
        let (a, b, bad) = (tmp("f1.png"), tmp("f2.png"), tmp("bad.png"));
        solid(6, 6, [9, 0, 0, 255]).save(&a).unwrap();
        solid(3, 9, [7, 0, 0, 255]).save(&b).unwrap();
        std::fs::write(&bad, b"not a picture").unwrap();
        let mut m = Media::files(vec![a, b], &Ini::default(), (60, 60)).unwrap();
        assert_eq!(play(&mut m, 2).iter().map(|f| f.0 >> 16).collect::<Vec<_>>(), [9, 7]);
        assert!(Media::file(&bad, &Ini::default(), (60, 60)).is_err());
        assert!(Media::files(vec![], &Ini::default(), (60, 60)).is_err());
    }
}
