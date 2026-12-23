//! Shader files: a small HLSL program that says which colour each pixel has.
//!
//! Direct3D 11 runs it on the graphics card, or on the CPU when there is none (WARP, part of
//! Windows). The picture is drawn off screen and read back, so it goes on the desktop the same
//! way as every other scene.
//!
//! A shader is a real program, even if all it can do is colours. So it cannot include other files,
//! and one that never finishes is given up on instead of being waited for.
use crate::ini::Ini;
use crate::media::oops;
use crate::scene::{Input, Rect, Scene, Tick};
use crate::video::card_name;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{s, w, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

const MAX_SOURCE: u64 = 1 << 20;
const MAX_COMPILE: Duration = Duration::from_secs(20);
/// A frame that takes longer than this is never going to be a wallpaper.
const MAX_FRAME: Duration = Duration::from_secs(4);
/// `time` starts over after this many seconds, because big numbers make movement jerky.
const HOUR: f64 = 3600.0;
const RETRY: Duration = Duration::from_secs(5);

/// Shaders that froze, one per line: when the file was saved, its path, what happened.
/// They are not run again until somebody saves them again.
static FROZEN: Mutex<Option<String>> = Mutex::new(None);
/// How `FROZEN` gets to the next process, see `runaway`.
pub const FROZEN_VAR: &str = "MEOWPAPER_FROZEN";
static RUNAWAY: AtomicBool = AtomicBool::new(false);

fn frozen() -> MutexGuard<'static, Option<String>> {
    let mut f = FROZEN.lock().unwrap_or_else(|e| e.into_inner());
    f.get_or_insert_with(|| std::env::var(FROZEN_VAR).unwrap_or_default());
    f
}

/// Without a graphics card, a shader that never finishes keeps every CPU core busy, and nothing
/// but the end of the process stops it. When that happened this gives the value of `FROZEN_VAR`
/// to start again with.
pub fn runaway() -> Option<String> {
    RUNAWAY.load(Ordering::Relaxed).then(|| frozen().clone().unwrap_or_default())
}

/// The start of this file's line in `FROZEN`.
fn mark(path: &Path) -> String {
    let saved = std::fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let saved = saved.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("{saved}\t{}\t", path.display())
}

/// Goes in front of every shader. README.md explains these.
const BEFORE: &str = "\
cbuffer Meowpaper : register(b0) { float2 size; float2 mouse; float time; float click; float seed; };
#line 1 \"yours\"
";
/// Goes after it. Alpha is 0 because the desktop wants 0x00RRGGBB.
const AFTER: &str = "
#line 1 \"meowpaper\"
float4 meowpaper_main(float4 at : SV_Position) : SV_Target { return float4(wall(at.xy), 0); }
";
/// One triangle, large enough to cover everything.
const COVER: &str = "\
float4 meowpaper_main(uint i : SV_VertexID) : SV_Position {
    return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1);
}";

/// The same values as `BEFORE`, in the same order.
#[repr(C)]
#[derive(Default)]
struct Values {
    size: [f32; 2],
    mouse: [f32; 2],
    time: f32,
    click: f32,
    seed: f32,
    unused: f32,
}

/// Loaded on first use, like the video DLLs (see video.rs and build.rs).
fn start() -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| unsafe {
            for dll in [w!("d3d11.dll"), w!("d3dcompiler_47.dll")] {
                LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .map_err(|_| "this Windows has no Direct3D 11, which shaders need")?;
            }
            Ok(())
        })
        .clone()
}

/// Compiler output, or its complaints as it wrote them.
fn compile_now(source: &str, target: PCSTR) -> Result<Vec<u8>, String> {
    let bytes = |b: &ID3DBlob| unsafe {
        std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec()
    };
    let (mut code, mut errors) = (None, None);
    let done = unsafe {
        // No include handler, so `#include` is an error.
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            s!("meowpaper_main"),
            target,
            0,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    match (done, code) {
        (Ok(()), Some(code)) => Ok(bytes(&code)),
        (r, _) => Err(match errors {
            Some(e) => String::from_utf8_lossy(&bytes(&e)).into_owned(),
            None => r.err().map_or("no result".into(), |e| e.message()),
        }),
    }
}

/// Turns `C:\somewhere\yours(12,5-9): error X3004: undeclared identifier 'x'` into
/// `line 12: undeclared identifier 'x'` with that line of the file below it.
fn explain(errors: &str, source: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for e in errors.lines() {
        let Some((place, what)) = e.split_once(": error ") else { continue };
        let what = what.split_once(": ").map_or(what, |w| w.1);
        let (file, line) = place.rsplit_once('(').unwrap_or((place, ""));
        let line = line.split([',', ')']).next().and_then(|n| n.parse::<usize>().ok());
        let text = match line {
            Some(n) if file.ends_with("yours") && n > source.lines().count() => format!("at the end: {what}"),
            Some(n) if file.ends_with("yours") => match source.lines().nth(n - n.min(1)) {
                Some(code) if !code.trim().is_empty() => format!("line {n}: {what}\n    {}", code.trim()),
                _ => format!("line {n}: {what}"),
            },
            // The complaint is about our own last lines, so something above them is missing.
            _ if file.ends_with("meowpaper") => {
                "there must be a function called `float3 wall(float2 pos)`, \
                 and every { ( and /* needs its closing half"
                    .into()
            }
            _ => what.to_string(),
        };
        if !out.contains(&text) {
            out.push(text);
        }
    }
    if out.is_empty() {
        return errors.trim().to_string();
    }
    let more = out.len().saturating_sub(4);
    out.truncate(4);
    if more > 0 {
        out.push(format!("...and {more} more"));
    }
    out.join("\n")
}

fn compile(source: &str) -> Result<Vec<u8>, String> {
    let whole = format!("{BEFORE}{source}{AFTER}");
    let (tell, told) = mpsc::channel();
    // Some loops keep the compiler busy for minutes, so it works where we can walk away from it.
    std::thread::spawn(move || tell.send(compile_now(&whole, s!("ps_5_0"))));
    match told.recv_timeout(MAX_COMPILE) {
        Ok(r) => r.map_err(|e| explain(&e, source)),
        Err(_) => Err("compiling takes too long. Is there a very long loop in it?".into()),
    }
}

fn read(path: &Path) -> Result<String, String> {
    if std::fs::metadata(path).map_err(|e| oops(path, e))?.len() > MAX_SOURCE {
        return Err(oops(path, "this file is too big to be a shader"));
    }
    let text = String::from_utf8(std::fs::read(path).map_err(|e| oops(path, e))?)
        .map_err(|_| oops(path, "this is not UTF-8 text"))?;
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

#[derive(Debug)]
enum Lost {
    /// Not our doing, for example a driver update: worth another try.
    Card,
    /// The shader's own fault. Trying again would only freeze the screen again.
    Shader(String),
    /// Like `Shader`, and it is still running.
    Runaway,
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    target: ID3D11Texture2D,
    /// A copy of `target` that the CPU may read.
    copy: ID3D11Texture2D,
    values: ID3D11Buffer,
    /// None = the CPU does the work
    card: Option<String>,
}

impl Gpu {
    fn new(code: &[u8], (w, h): (u32, u32)) -> Result<Gpu, String> {
        let bad = |e: windows::core::Error| format!("Direct3D: {}", e.message());
        const NONE: &str = "Direct3D gave no answer";
        unsafe {
            let (mut device, mut context) = (None, None);
            let mut open = |kind| {
                D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_FLAG(0),
                    Some(&[D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            open(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| open(D3D_DRIVER_TYPE_WARP)).map_err(bad)?;
            let (device, context): (ID3D11Device, ID3D11DeviceContext) = (device.ok_or(NONE)?, context.ok_or(NONE)?);

            let mut about = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let (mut target, mut copy, mut view) = (None, None, None);
            device.CreateTexture2D(&about, None, Some(&mut target)).map_err(bad)?;
            about.Usage = D3D11_USAGE_STAGING;
            about.BindFlags = 0;
            about.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            device.CreateTexture2D(&about, None, Some(&mut copy)).map_err(bad)?;
            let (target, copy): (ID3D11Texture2D, ID3D11Texture2D) = (target.ok_or(NONE)?, copy.ok_or(NONE)?);
            device.CreateRenderTargetView(&target, None, Some(&mut view)).map_err(bad)?;

            let about = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<Values>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let (mut values, mut cover, mut paint) = (None, None, None);
            device.CreateBuffer(&about, None, Some(&mut values)).map_err(bad)?;
            device.CreateVertexShader(&compile_now(COVER, s!("vs_5_0"))?, None, Some(&mut cover)).map_err(bad)?;
            device.CreatePixelShader(code, None, Some(&mut paint)).map_err(bad)?;

            // Nothing else draws with this device, so it only has to be told once.
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(cover.as_ref(), None);
            context.PSSetShader(paint.as_ref(), None);
            context.PSSetConstantBuffers(0, Some(&[values.clone()]));
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.OMSetRenderTargets(Some(&[view]), None);
            Ok(Gpu { card: card_name(&device), device, context, target, copy, values: values.ok_or(NONE)? })
        }
    }

    /// Draws one frame into `out`. After an error this Gpu is of no more use.
    fn draw(&self, values: &Values, (w, h): (usize, usize), out: &mut [u32]) -> Result<(), Lost> {
        assert!(out.len() >= w * h);
        let c = &self.context;
        unsafe {
            c.UpdateSubresource(&self.values, 0, None, (values as *const Values).cast(), 0, 0);
            c.Draw(3, 0);
            c.CopyResource(&self.copy, &self.target);
            c.Flush();
            let start = Instant::now();
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // Asking politely instead of blocking, because some shaders never finish.
            while let Err(e) =
                c.Map(&self.copy, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut mapped))
            {
                if e.code() != DXGI_ERROR_WAS_STILL_DRAWING {
                    let why = self.device.GetDeviceRemovedReason().err().unwrap_or(e).code();
                    return Err(match why {
                        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET => Lost::Card,
                        DXGI_ERROR_DEVICE_HUNG => {
                            Lost::Shader("Windows stopped this shader because a frame took too long".into())
                        }
                        _ => Lost::Shader(format!("the graphics card gave up on this shader: {}", why.message())),
                    });
                }
                if start.elapsed() > MAX_FRAME {
                    return Err(Lost::Runaway);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            for (y, row) in out[..w * h].chunks_exact_mut(w).enumerate() {
                let from = mapped.pData.cast::<u8>().add(mapped.RowPitch as usize * y);
                std::ptr::copy_nonoverlapping(from, row.as_mut_ptr().cast::<u8>(), w * 4);
            }
            c.Unmap(&self.copy, 0);
        }
        Ok(())
    }
}

pub struct Shader {
    path: PathBuf,
    mark: String,
    code: Vec<u8>,
    /// None while waiting for the graphics card to come back, or after `failed`
    gpu: Option<Gpu>,
    size: (u32, u32),
    screen: (i32, i32),
    /// Screen pixels per shader pixel, both ways.
    pixel: i32,
    every: Duration,
    start: Instant,
    clicked: Option<Instant>,
    seed: f32,
    note: String,
    failed: Option<String>,
}

impl Shader {
    pub fn open(path: &Path, ini: &Ini, screen: (i32, i32), seed: u32) -> Result<Shader, String> {
        start()?;
        let mark = mark(path);
        if let Some(why) = frozen().iter().flat_map(|f| f.lines()).find_map(|l| l.strip_prefix(&mark)) {
            return Err(why.to_string());
        }
        let code = compile(&read(path)?).map_err(|e| oops(path, e))?;
        let pixel = ini.num("pixel", 1.0, 1.0, 64.0) as i32;
        let up = |v: i32| ((v.max(1) + pixel - 1) / pixel) as u32;
        let size = (up(screen.0), up(screen.1));
        let gpu = Gpu::new(&code, size).map_err(|e| oops(path, e))?;
        let on = gpu.card.as_deref().unwrap_or("the CPU");
        let mut s = Shader {
            path: path.to_path_buf(),
            mark,
            note: format!("shader on {on}"),
            code,
            gpu: Some(gpu),
            size,
            screen,
            pixel,
            every: Duration::from_secs_f32(1.0 / ini.num("fps", 30.0, 0.1, 60.0)),
            start: Instant::now(),
            clicked: None,
            seed: (seed % 10_007) as f32 / 10_007.0,
            failed: None,
        };
        // One frame now, so that a shader that never finishes is refused on import.
        s.draw((0.0, 0.0), &mut vec![0; (size.0 * size.1) as usize]);
        match s.failed.take() {
            Some(e) => Err(e),
            None => Ok(s),
        }
    }

    fn values(&self, mouse: (f32, f32)) -> Values {
        let at = |m: f32, screen: i32| (m + 1.0) / 2.0 * screen as f32 / self.pixel as f32;
        Values {
            size: [self.size.0 as f32, self.size.1 as f32],
            mouse: [at(mouse.0, self.screen.0), at(mouse.1, self.screen.1)],
            time: (self.start.elapsed().as_secs_f64() % HOUR) as f32,
            click: self.clicked.map_or(HOUR, |c| c.elapsed().as_secs_f64().min(HOUR)) as f32,
            seed: self.seed,
            unused: 0.0,
        }
    }

    /// True when `out` holds a new picture.
    fn draw(&mut self, mouse: (f32, f32), out: &mut [u32]) -> bool {
        if self.gpu.is_none() {
            self.gpu = Gpu::new(&self.code, self.size).ok();
        }
        let Some(gpu) = &self.gpu else { return false };
        let Err(lost) = gpu.draw(&self.values(mouse), self.size(), out) else { return true };
        let gpu = self.gpu.take();
        let why = match lost {
            Lost::Card => return false,
            Lost::Shader(why) => why,
            Lost::Runaway => {
                // Letting go of a device that is still busy would wait for it, so it is left behind.
                std::mem::forget(gpu);
                RUNAWAY.store(true, Ordering::Relaxed);
                format!("one frame takes longer than {} seconds, so it was stopped", MAX_FRAME.as_secs())
            }
        };
        let why = oops(&self.path, why);
        frozen().get_or_insert_default().push_str(&format!("{}{why}\n", self.mark));
        self.failed = Some(why);
        false
    }
}

impl Scene for Shader {
    fn size(&self) -> (usize, usize) {
        (self.size.0 as usize, self.size.1 as usize)
    }
    fn dest(&self) -> Rect {
        Rect { x: 0, y: 0, w: self.size.0 as i32 * self.pixel, h: self.size.1 as i32 * self.pixel }
    }
    fn note(&self) -> &str {
        &self.note
    }
    fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn frame(&mut self, input: &Input, out: &mut [u32]) -> Tick {
        if self.failed.is_some() {
            return Tick { changed: false, wait: RETRY };
        }
        let now = Instant::now();
        if input.clicked {
            self.clicked = Some(now);
        }
        if !self.draw(input.mouse, out) {
            return Tick { changed: false, wait: RETRY };
        }
        // A heavy shader gets fewer frames, so that at least half the time is left for everyone else.
        Tick { changed: true, wait: self.every.max(now.elapsed() * 2) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_INPUT: Input = Input { ms: 0.0, mouse: (0.0, 0.0), clicked: false, late: Duration::ZERO };

    fn write(name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let d = std::env::temp_dir().join(format!("meowpaper-shader-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), text).unwrap();
        d.join(name)
    }
    fn open(name: &str, text: &str, ini: &str, screen: (i32, i32)) -> Result<Shader, String> {
        Shader::open(&write(name, text), &Ini::parse(ini), screen, 5)
    }
    fn shoot(s: &mut Shader, input: &Input) -> Vec<u32> {
        let mut px = vec![7; s.size().0 * s.size().1];
        assert!(s.frame(input, &mut px).changed, "{:?}", s.failed);
        px
    }

    #[test]
    fn every_pixel_in_its_place() {
        let text = "\u{feff}// 貓\r\nfloat3 wall(float2 pos) { return float3(floor(pos) / 255, size.x / 255); }";
        let mut s = open("place.hlsl", text, "", (70, 30)).unwrap();
        let px = shoot(&mut s, &NO_INPUT);
        for (i, p) in px.iter().enumerate() {
            assert_eq!(*p, ((i % 70) << 16 | (i / 70) << 8 | 70) as u32, "{i}");
        }
        assert_eq!(s.dest(), Rect { x: 0, y: 0, w: 70, h: 30 });
    }

    #[test]
    fn big_pixels_cover_the_screen() {
        let s = open("big.hlsl", "float3 wall(float2 pos) { return 1; }", "pixel=8", (100, 64)).unwrap();
        assert_eq!((s.size(), s.dest()), ((13, 8), Rect { x: 0, y: 0, w: 104, h: 64 }));
    }

    #[test]
    fn time_mouse_and_click_arrive() {
        let text = "float3 wall(float2 pos) { return float3(time, mouse.x, click) / 255; }";
        let mut s = open("values.hlsl", text, "pixel=2", (200, 100)).unwrap();
        s.start = Instant::now() - Duration::from_secs(3600 + 40);
        let right = Input { mouse: (1.0, 0.0), clicked: true, ..NO_INPUT };
        assert_eq!(shoot(&mut s, &NO_INPUT)[0], 0x2832ff); // 40 s, in the middle, never clicked
        assert_eq!(shoot(&mut s, &right)[0], 0x286400);
        s.clicked = Some(Instant::now() - Duration::from_secs(9));
        assert_eq!(shoot(&mut s, &NO_INPUT)[0], 0x283209);
    }

    #[test]
    fn mistakes_name_the_line() {
        let e = |text: &str| open("oops.hlsl", text, "", (8, 8)).err().expect(text);
        let typo = e("float3 wall(float2 pos)\n{\n    return colour;\n}\n");
        assert!(typo.contains("oops.hlsl: line 3: undeclared identifier 'colour'\n    return colour;"), "{typo}");
        for text in ["", "float3 paint(float2 p) { return 1; }", "float3 wall(float2 pos) { return 1;", "/* float3"] {
            let m = e(text);
            assert!(m.contains("float3 wall(float2 pos)") || m.contains("at the end"), "{text}: {m}");
        }
        assert!(e("float3 paint(float2 p) { return 1; }").contains("float3 wall(float2 pos)"));
        let many = e(&format!("float3 wall(float2 p) {{\n{}return 1; }}", "a = 1;\nb = 2;\n".repeat(9)));
        assert!(many.lines().count() < 12, "{many}");
        let p = write("utf16.hlsl", [0xff, 0xfe, b'f', 0]);
        assert!(Shader::open(&p, &Ini::default(), (8, 8), 1).err().unwrap().contains("UTF-8"));
    }

    #[test]
    fn cannot_read_other_files() {
        let other = write("other.hlsl", "float3 wall(float2 pos) { return 1; }");
        for name in ["other.hlsl", &other.display().to_string()] {
            let e = open("include.hlsl", &format!("#include \"{name}\""), "", (8, 8)).err().unwrap();
            assert!(e.contains("line 1"), "{e}");
        }
    }

    /// Not part of the normal run: on a real card this makes Windows restart the driver.
    /// `cargo test --release endless -- --ignored --nocapture`
    #[test]
    #[ignore = "freezes the screen for a moment on a real graphics card"]
    fn endless_shader_is_given_up() {
        let text = "float3 wall(float2 pos) { float x = pos.x; [loop] while (x > -1) x = frac(x + 0.1); return x; }";
        let start = Instant::now();
        let e = open("endless.hlsl", text, "", (640, 360)).err().unwrap();
        println!("{:?}: {e}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(30));
        // Not run a second time, unless it was saved again.
        let p = std::env::temp_dir().join(format!("meowpaper-shader-{}", std::process::id())).join("endless.hlsl");
        let start = Instant::now();
        assert_eq!(Shader::open(&p, &Ini::default(), (640, 360), 1).err().unwrap(), e);
        assert!(start.elapsed() < Duration::from_millis(500));
        assert_eq!(frozen().as_ref().unwrap().lines().count(), 1);
    }

    /// Saves frames of a shader as pictures, for a README:
    /// `$env:SHADER="C:\x.hlsl"; $env:FRAMES="C:\out"; cargo test --release save_frames -- --ignored`
    #[test]
    #[ignore = "a tool, not a check"]
    fn save_frames() {
        let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("set {n}"));
        let number = |n: &str, d: f32| std::env::var(n).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let mut s = Shader::open(Path::new(&var("SHADER")), &Ini::parse("pixel=3"), (1440, 810), 5).unwrap();
        for i in 0..number("COUNT", 40.0) as u32 {
            let t = number("FROM", 0.0) + i as f32 / number("FPS", 10.0);
            s.start = Instant::now() - Duration::from_secs_f32(t);
            let px = shoot(&mut s, &NO_INPUT);
            let (w, h) = s.size();
            image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
                let [_, r, g, b] = px[y as usize * w + x as usize].to_be_bytes();
                image::Rgb([r, g, b])
            })
            .save(Path::new(&var("FRAMES")).join(format!("{i:03}.png")))
            .unwrap();
        }
    }

    /// How fast is the bundled one here, without touching the desktop? See video.rs.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn shader_speed() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("walls/bad-signal/shader.hlsl");
        for (screen, ini) in [((1280, 800), "pixel=3"), ((1280, 800), ""), ((1920, 1080), ""), ((3840, 2160), "")] {
            let mut s = Shader::open(&p, &Ini::parse(ini), screen, 1).unwrap();
            let start = Instant::now();
            let mut n = 0;
            while start.elapsed() < Duration::from_secs(2) {
                shoot(&mut s, &NO_INPUT);
                n += 1;
            }
            println!("{:?} {}: {:.1} ms per frame", s.size(), s.note, 2000.0 / n as f32);
        }
    }
}
