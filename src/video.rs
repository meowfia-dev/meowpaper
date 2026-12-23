//! Video files, decoded by Media Foundation, the player that comes with Windows.
//!
//! The graphics card does the decoding and scaling when it can, the CPU does it otherwise.
//! Either way we get finished frames of exactly the size we asked for. Sound is never opened.
use crate::ini::Ini;
use crate::media::{look, oops, Look};
use crate::scene::{Input, Rect, Scene, Tick};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

type Win<T> = windows::core::Result<T>;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const MAX_SIDE: u32 = 16384;
/// Later than this means we were paused, not slow: carry on instead of catching up.
const PAUSED: Duration = Duration::from_millis(500);
const MAX_SKIP: u32 = 4;
const RETRY: Duration = Duration::from_secs(5);

/// Loads Media Foundation the first time a video is opened, so pictures never pay for it.
/// build.rs marks these DLLs as delay-loaded: they are missing on Windows N, and calling
/// into a missing one would crash, so nothing below may run before this says Ok.
fn start() -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| unsafe {
            for dll in [w!("mfplat.dll"), w!("mfreadwrite.dll"), w!("d3d11.dll")] {
                LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| {
                    "Windows has no Media Foundation here (on Windows N, install the Media Feature Pack)"
                })?;
            }
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| format!("Media Foundation: {}", e.message()))
        })
        .clone()
}

/// What the graphics card is called. None = Microsoft's pretend card, where the CPU does everything.
pub fn card_name(device: &ID3D11Device) -> Option<String> {
    let about = unsafe { device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.GetDesc().ok()? };
    let name = String::from_utf16_lossy(&about.Description);
    ((about.VendorId, about.DeviceId) != (0x1414, 0x8c)).then(|| name.trim_end_matches('\0').to_string())
}

#[derive(Clone)]
struct Card {
    manager: IMFDXGIDeviceManager,
    name: String,
}

/// The graphics card, wrapped the way Media Foundation wants it. None = no usable card.
fn graphics() -> Option<Card> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .ok()?;
        let device = device?;
        let name = card_name(&device)?; // the pretend card would only add extra steps
        // The decoder uses the device from its own threads.
        let _ = device.cast::<ID3D11Multithread>().ok()?.SetMultithreadProtected(true);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager).ok()?;
        let manager: IMFDXGIDeviceManager = manager?;
        manager.ResetDevice(&device, token).ok()?;
        Some(Card { manager, name })
    }
}

fn pair(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}
fn unpair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// num/den, squeezed until both fit in 32 bits
fn ratio(mut num: u64, mut den: u64) -> u64 {
    let (mut a, mut b) = (num, den);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (num, den) = (num / a.max(1), den / a.max(1));
    while num.max(den) > u32::MAX as u64 {
        (num, den) = (num >> 1, den >> 1);
    }
    unpair(num.max(1) as u32, den.max(1) as u32)
}

/// "H264", "HEVC"...: the first four bytes of the type id are readable text for most codecs.
fn codec(t: &IMFMediaType) -> String {
    let id = unsafe { t.GetGUID(&MF_MT_SUBTYPE) }.map_or(0, |g| g.data1).to_le_bytes();
    if id.iter().all(|c| c.is_ascii_graphic()) {
        String::from_utf8_lossy(&id).into_owned()
    } else {
        "an unknown format".into()
    }
}

struct Reader {
    reader: IMFSourceReader,
    size: (u32, u32),
    look: Look,
    codec: String,
    card: Option<Card>,
}

enum Next {
    Frame(IMFSample, Duration),
    End,
}

impl Reader {
    fn open(path: &Path, ini: &Ini, screen: (i32, i32), card: Option<Card>) -> Result<Reader, String> {
        let not_video = |e: windows::core::Error| match e.code() {
            MF_E_UNSUPPORTED_BYTESTREAM_TYPE => oops(path, "this is not a video Windows can read"),
            MF_E_INVALIDSTREAMNUMBER => oops(path, "there is no picture in this file, only sound"),
            _ => oops(path, format!("cannot open this video: {}", e.message())),
        };
        if std::fs::metadata(path).map_err(|e| oops(path, e))?.len() == 0 {
            return Err(oops(path, "this file is empty"));
        }
        unsafe {
            let mut options = None;
            MFCreateAttributes(&mut options, 2).map_err(not_video)?;
            let options: IMFAttributes = options.ok_or("no attributes")?;
            // Lets the reader convert colours and scale, on the graphics card if there is one.
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(not_video)?;
            if let Some(card) = &card {
                options.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &card.manager).map_err(not_video)?;
            }
            // Opened as a plain file, never as a URL: a wallpaper cannot make us go online.
            let name = HSTRING::from(path);
            let bytes = MFCreateFile(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                PCWSTR(name.as_ptr()),
            )
            .map_err(not_video)?;
            let reader = MFCreateSourceReaderFromByteStream(&bytes, &options).map_err(not_video)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(not_video)?;
            reader.SetStreamSelection(VIDEO, true).map_err(not_video)?;

            let native = reader.GetNativeMediaType(VIDEO, 0).map_err(not_video)?;
            let codec = codec(&native);
            let (w, h) = pair(native.GetUINT64(&MF_MT_FRAME_SIZE).map_err(not_video)?);
            if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
                return Err(oops(path, format!("a {w}x{h} video is not supported")));
            }
            // Some videos have pixels that are not square.
            let (pn, pd) = match pair(native.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).unwrap_or(0)) {
                (n, d) if n > 0 && d > 0 => (n as u64, d as u64),
                _ => (1, 1),
            };
            let wide = (w as u64 * pn / pd).clamp(1, MAX_SIDE as u64) as u32;
            // Phones film sideways and leave a note. Windows turns the picture, we swap the sides.
            let turned = matches!(native.GetUINT32(&MF_MT_VIDEO_ROTATION), Ok(90 | 270));
            let shown = if turned { (h, wide) } else { (wide, h) };
            let look = look(ini, shown, screen);
            // Ask for the size on screen. Pixel art stays small and is enlarged when drawn.
            let size = if look.smooth { (look.dest.w as u32, look.dest.h as u32) } else { shown };

            let want = MFCreateMediaType().map_err(not_video)?;
            let set = || -> Win<()> {
                want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                want.SetUINT64(&MF_MT_FRAME_SIZE, unpair(size.0, size.1))?;
                // Same overall shape as the source, or Windows adds black bars of its own.
                let (sw, sh) = (size.0 as u64, size.1 as u64);
                want.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, ratio(shown.0 as u64 * sh, shown.1 as u64 * sw))?;
                want.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                want.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255.0 as u32)?;
                want.SetUINT32(&MF_MT_DEFAULT_STRIDE, size.0 * 4)?;
                reader.SetCurrentMediaType(VIDEO, None, &want)
            };
            set().map_err(|e| match e.code() {
                MF_E_TOPO_CODEC_NOT_FOUND | MF_E_INVALIDMEDIATYPE => {
                    oops(path, format!("this PC has no decoder for {codec} video. Ordinary H.264 (yuv420p) works"))
                }
                _ => oops(path, format!("cannot play this {codec} video: {}", e.message())),
            })?;
            Ok(Reader { reader, size, look, codec, card })
        }
    }

    fn next(&self) -> Win<Next> {
        // Empty answers are normal now and then, endless ones are not.
        for _ in 0..1000 {
            let (mut flags, mut sample) = (0u32, None);
            unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))? };
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(E_FAIL.into());
            }
            if let Some(s) = sample {
                let ticks = unsafe { s.GetSampleDuration() }.unwrap_or(0); // 100 ns each
                let time = match ticks {
                    1..=100_000_000 => Duration::from_nanos(ticks as u64 * 100),
                    _ => Duration::from_millis(33),
                };
                return Ok(Next::Frame(s, time));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(Next::End);
            }
        }
        Err(E_FAIL.into())
    }

    /// The next frame, going back to the start when the video ends or breaks off.
    fn next_looping(&self) -> Win<(IMFSample, Duration)> {
        if let Ok(Next::Frame(s, t)) = self.next() {
            return Ok((s, t));
        }
        unsafe { self.reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &0i64.into())? };
        match self.next()? {
            Next::Frame(s, t) => Ok((s, t)),
            Next::End => Err(E_FAIL.into()),
        }
    }

    fn copy(&self, sample: &IMFSample, out: &mut [u32]) -> Win<()> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        assert!(out.len() >= w * h);
        unsafe {
            let buffer = match sample.GetBufferCount()? {
                1 => sample.GetBufferByIndex(0)?,
                _ => sample.ConvertToContiguousBuffer()?,
            };
            let flat = buffer.cast::<IMF2DBuffer2>()?;
            let (mut top, mut pitch, mut from, mut len) = (null_mut(), 0i32, null_mut(), 0u32);
            flat.Lock2DSize(MF2DBuffer_LockFlags_Read, &mut top, &mut pitch, &mut from, &mut len)?;
            // `top` is the first row, and rows may go upwards in memory.
            let first = top as isize - from as isize;
            let last = first + pitch as isize * (h as isize - 1);
            let fits = first.min(last) >= 0 && first.max(last) + w as isize * 4 <= len as isize;
            if fits {
                for (y, row) in out[..w * h].chunks_exact_mut(w).enumerate() {
                    let src = top.offset(pitch as isize * y as isize);
                    std::ptr::copy_nonoverlapping(src, row.as_mut_ptr().cast::<u8>(), w * 4);
                }
            }
            flat.Unlock2D()?;
            if fits { Ok(()) } else { Err(E_FAIL.into()) }
        }
    }
}

pub struct Video {
    path: PathBuf,
    ini: Ini,
    screen: (i32, i32),
    /// None after a failure, for example when the graphics driver restarted
    reader: Option<Reader>,
    first: Option<(IMFSample, Duration)>,
    size: (u32, u32),
    look: Look,
    note: String,
}

impl Video {
    pub fn open(path: &Path, ini: &Ini, screen: (i32, i32)) -> Result<Video, String> {
        start()?;
        let (reader, first) = Self::ready(path, ini, screen)?;
        let how = reader.card.as_ref().map_or("the CPU", |c| &c.name).to_string();
        Ok(Video {
            path: path.to_path_buf(),
            ini: ini.clone(),
            screen,
            size: reader.size,
            look: reader.look,
            note: format!("{} video on {how}", reader.codec),
            reader: Some(reader),
            first: Some(first),
        })
    }

    /// Opens the file and decodes one frame, because some failures only show up then.
    fn ready(path: &Path, ini: &Ini, screen: (i32, i32)) -> Result<(Reader, (IMFSample, Duration)), String> {
        let attempt = |card| {
            let r = Reader::open(path, ini, screen, card)?;
            match r.next() {
                Ok(Next::Frame(s, t)) => {
                    let mut px = vec![0; r.size.0 as usize * r.size.1 as usize];
                    r.copy(&s, &mut px).map_err(|e| oops(path, format!("cannot read frames: {}", e.message())))?;
                    Ok((r, (s, t)))
                }
                Ok(Next::End) => Err(oops(path, "there are no frames in this video")),
                Err(e) => Err(oops(path, format!("cannot decode this {} video ({}). Ordinary H.264 (yuv420p) works", r.codec, e.message()))),
            }
        };
        if let Some(card) = graphics() {
            if let Ok(r) = attempt(Some(card)) {
                return Ok(r);
            }
        }
        attempt(None)
    }

    fn advance(&mut self) -> Option<(IMFSample, Duration)> {
        if self.reader.is_none() {
            let (r, first) = Self::ready(&self.path, &self.ini, self.screen).ok()?;
            if r.size != self.size {
                return None; // the file was swapped for another one
            }
            (self.reader, self.first) = (Some(r), Some(first));
        }
        self.first.take().or_else(|| self.reader.as_ref()?.next_looping().ok())
    }
}

impl Scene for Video {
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
    fn note(&self) -> &str {
        &self.note
    }

    fn frame(&mut self, input: &Input, out: &mut [u32]) -> Tick {
        let late = if input.late < PAUSED { input.late } else { Duration::ZERO };
        let mut wait = Duration::ZERO;
        let mut skipped = 0;
        let ok = loop {
            let Some((sample, time)) = self.advance() else { break false };
            wait += time;
            // This frame's turn is already over: the PC is too slow, so drop it to keep pace.
            if late > wait && skipped < MAX_SKIP {
                skipped += 1;
                continue;
            }
            break self.reader.as_ref().is_some_and(|r| r.copy(&sample, out).is_ok());
        };
        if !ok {
            (self.reader, self.first) = (None, None);
            return Tick { changed: false, wait: RETRY };
        }
        Tick { changed: true, wait }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const NO_INPUT: Input = Input { ms: 0.0, mouse: (0.0, 0.0), clicked: false, late: Duration::ZERO };

    /// Makes a 320x180 H.264 file at 10 fps with one plain colour per frame.
    pub fn write_mp4(path: &Path, colours: &[u32]) {
        write_turned_mp4(path, colours, 0)
    }

    fn write_turned_mp4(path: &Path, colours: &[u32], degrees: u32) {
        start().unwrap();
        let _ = std::fs::remove_file(path);
        let kind = |sub: &windows::core::GUID| unsafe {
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, sub).unwrap();
            t.SetUINT64(&MF_MT_FRAME_SIZE, unpair(320, 180)).unwrap();
            t.SetUINT64(&MF_MT_FRAME_RATE, unpair(10, 1)).unwrap();
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, unpair(1, 1)).unwrap();
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
            t
        };
        unsafe {
            let sink = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None).unwrap();
            let to = kind(&MFVideoFormat_H264);
            to.SetUINT32(&MF_MT_AVG_BITRATE, 1_000_000).unwrap();
            to.SetUINT32(&MF_MT_VIDEO_ROTATION, degrees).unwrap();
            let stream = sink.AddStream(&to).unwrap();
            sink.SetInputMediaType(stream, &kind(&MFVideoFormat_RGB32), None).unwrap();
            sink.BeginWriting().unwrap();
            for (i, c) in colours.iter().enumerate() {
                let buffer = MFCreateMemoryBuffer(320 * 180 * 4).unwrap();
                let mut p = null_mut();
                buffer.Lock(&mut p, None, None).unwrap();
                std::slice::from_raw_parts_mut(p.cast::<u32>(), 320 * 180).fill(*c);
                buffer.Unlock().unwrap();
                buffer.SetCurrentLength(320 * 180 * 4).unwrap();
                let s = MFCreateSample().unwrap();
                s.AddBuffer(&buffer).unwrap();
                s.SetSampleTime(i as i64 * 1_000_000).unwrap();
                s.SetSampleDuration(1_000_000).unwrap();
                sink.WriteSample(stream, &s).unwrap();
            }
            sink.Finalize().unwrap();
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("meowpaper-video-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }
    /// 'r', 'b' or '?' for a pixel that is close enough
    fn hue(c: u32) -> char {
        match (c >> 16 & 255, c >> 8 & 255, c & 255) {
            (240.., 0..=15, 0..=15) => 'r',
            (0..=15, 0..=15, 240..) => 'b',
            _ => '?',
        }
    }
    const RED: u32 = 0xff0000;
    const BLUE: u32 = 0x0000ff;

    #[test]
    fn plays_in_order_and_loops() {
        let p = tmp("loop.mp4");
        write_mp4(&p, &[RED, RED, RED, BLUE, BLUE]);
        let mut v = Video::open(&p, &Ini::default(), (640, 360)).unwrap();
        // 320 wide counts as pixel art, so it stays small and is enlarged when drawn
        assert_eq!((v.size(), v.smooth()), ((320, 180), false));
        let mut px = vec![0; 320 * 180];
        let mut seen = String::new();
        for _ in 0..12 {
            let t = v.frame(&NO_INPUT, &mut px);
            assert!(t.changed);
            assert_eq!(t.wait.as_millis(), 100);
            seen.push(hue(px[0]));
        }
        assert_eq!(seen, "rrrbbrrrbbrr");
    }

    #[test]
    fn fills_what_it_is_told_to() {
        let p = tmp("fit.mp4");
        write_mp4(&p, &[RED; 3]);
        for fit in ["stretch", "cover", "contain"] {
            let ini = Ini::parse(&format!("fit={fit}\nscale=smooth"));
            let mut v = Video::open(&p, &ini, (200, 300)).unwrap();
            let (w, h) = v.size();
            assert_eq!((w as i32, h as i32), (v.dest().w, v.dest().h));
            let mut px = vec![0; w * h];
            v.frame(&NO_INPUT, &mut px);
            for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (w / 2, h / 2)] {
                assert_eq!(hue(px[y * w + x]), 'r', "{fit} {w}x{h} at {x},{y}: {:06x}", px[y * w + x]);
            }
        }
    }

    #[test]
    fn phone_videos_stand_up() {
        let p = tmp("phone.mp4");
        for degrees in [90, 180, 270] {
            write_turned_mp4(&p, &[RED; 3], degrees);
            let mut v = Video::open(&p, &Ini::parse("fit=contain\nscale=smooth"), (640, 360)).unwrap();
            let (w, h) = v.size();
            assert_eq!(h > w, degrees != 180, "{degrees}: {w}x{h}");
            let mut px = vec![0; w * h];
            v.frame(&NO_INPUT, &mut px);
            for i in [0, w - 1, w * (h - 1), w * h - 1] {
                assert_eq!(hue(px[i]), 'r', "{degrees}: black bars?");
            }
        }
    }

    #[test]
    fn drops_frames_when_late_but_not_after_a_pause() {
        let p = tmp("late.mp4");
        write_mp4(&p, &[RED; 10]);
        let mut v = Video::open(&p, &Ini::default(), (320, 180)).unwrap();
        let mut px = vec![0; 320 * 180];
        let mut wait = |ms| {
            let input = Input { late: Duration::from_millis(ms), ..NO_INPUT };
            v.frame(&input, &mut px).wait.as_millis()
        };
        assert_eq!(wait(15), 100);
        assert_eq!(wait(250), 300); // two dropped, one shown, and we are back on time
        assert_eq!(wait(60_000), 100);
    }

    /// How fast can this PC go? Decodes for ten seconds without touching the desktop:
    /// `$env:CLIP="C:\x.mp4"; cargo test --release speed -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn speed() {
        let clip = std::env::var("CLIP").expect("set CLIP to a video file");
        let mut v = Video::open(Path::new(&clip), &Ini::default(), (1920, 1080)).unwrap();
        println!("{} -> {:?}", v.note, v.size());
        let mut px = vec![0; v.size().0 * v.size().1];
        for _ in 0..10 {
            let (start, mut n, mut worst) = (std::time::Instant::now(), 0, Duration::ZERO);
            while start.elapsed() < Duration::from_secs(1) {
                let one = std::time::Instant::now();
                v.frame(&NO_INPUT, &mut px);
                worst = worst.max(one.elapsed());
                n += 1;
            }
            println!("{n} frames/s, {:.1} ms each, worst {:.1} ms", 1000.0 / n as f32, worst.as_secs_f32() * 1000.0);
        }
    }

    #[test]
    fn broken_files_are_errors() {
        let good = tmp("good.mp4");
        write_mp4(&good, &[RED; 5]);
        let bytes = std::fs::read(&good).unwrap();
        for (name, data) in [
            ("empty.mp4", &b""[..]),
            ("text.mp4", b"this is not a video at all"),
            ("half.mp4", &bytes[..bytes.len() / 2]),
        ] {
            let p = tmp(name);
            std::fs::write(&p, data).unwrap();
            let e = Video::open(&p, &Ini::default(), (320, 180)).err().expect(name);
            assert!(e.contains(name) && e.len() > name.len() + 10, "{e}");
        }
        assert!(Video::open(&tmp("missing.mp4"), &Ini::default(), (320, 180)).is_err());
    }
}
