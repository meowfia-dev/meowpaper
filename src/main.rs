#![windows_subsystem = "windows"]
//! meowpaper: a tiny live wallpaper player. See README.md for the commands.
mod desktop;
mod ini;
mod library;
mod media;
mod notice;
mod scene;
mod shader;
mod shasha;
mod video;

use desktop::{wide, Monitor, Wall};
use ini::Ini;
use notice::Notice;
use scene::{Input, Scene};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION};

const HELP: &str = "\
meowpaper                 start (settings: meowpaper.ini)
meowpaper stop            stop and bring the normal wallpaper back
meowpaper list            show what is in the walls folder
meowpaper use NAME        switch wallpaper
meowpaper import PATH     copy a picture, video, shader or folder into walls and use it
  --home DIR              use DIR instead of the folder meowpaper.exe is in
  --log                   write speed numbers to meowpaper.log every 5 seconds

You can also drop a picture, a video or a shader onto meowpaper.exe.";

/// A windows-subsystem program has no console of its own, so borrow the caller's.
fn borrow_console() -> bool {
    unsafe { !GetStdHandle(STD_OUTPUT_HANDLE).is_null() || AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
}

fn say(text: &str) {
    if borrow_console() {
        println!("{text}");
    } else {
        unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("meowpaper").as_ptr(), MB_ICONINFORMATION) };
    }
}

fn fail(text: &str) -> ! {
    say(text);
    std::process::exit(1)
}

struct Home(PathBuf);

impl Home {
    fn ini(&self) -> PathBuf {
        self.0.join("meowpaper.ini")
    }
    fn walls(&self) -> PathBuf {
        self.0.join("walls")
    }
    fn settings(&self) -> Ini {
        Ini::parse(&std::fs::read_to_string(self.ini()).unwrap_or_default())
    }
    fn choose(&self, name: &str) -> Result<(), String> {
        let old = std::fs::read_to_string(self.ini()).unwrap_or_default();
        std::fs::write(self.ini(), ini::set_key(&old, "wall", name)).map_err(|e| e.to_string())
    }
    fn log(&self, s: &str) {
        let p = self.0.join("meowpaper.log");
        // Start over rather than grow forever.
        let big = std::fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20);
        let f = std::fs::OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(p);
        if let Ok(mut f) = f {
            let _ = writeln!(f, "{s}");
        }
    }
}

/// Wallpaper for monitor `i` (0 = primary): `wall.2`, or `wall`, or Shasha.
fn wall_name(cfg: &Ini, i: usize) -> String {
    cfg.get(&format!("wall.{}", i + 1)).or(cfg.get("wall")).unwrap_or("shasha").to_string()
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// One monitor with its wallpaper.
struct Stage {
    monitor: Monitor,
    wall: Wall,
    scene: Box<dyn Scene>,
    px: Vec<u32>,
    next: Instant,
    drawn: Instant,
    paused: bool,
    was_down: bool,
}

/// Changes to any of these mean: build the stages again.
#[derive(PartialEq)]
struct Stamp {
    monitors: Vec<Monitor>,
    files: Vec<Option<SystemTime>>,
}

fn stamp(home: &Home) -> Stamp {
    let cfg = home.settings();
    let monitors = desktop::monitors();
    let mut files = vec![modified(&home.ini())];
    for i in 0..monitors.len() {
        let watched = library::watch_files(&home.walls(), &wall_name(&cfg, i));
        files.extend(watched.iter().map(|p| modified(p)));
    }
    Stamp { monitors, files }
}

fn notice(why: &str, m: &Monitor) -> Box<dyn Scene> {
    let text = format!("meowpaper cannot show this wallpaper.\n\n{why}\n\nSave a fixed file and it will try again.");
    Box::new(Notice::new(text, (m.area.w, m.area.h)))
}

/// The bool is true when the desktop was not ready (explorer still starting): try again soon.
fn build(home: &Home, monitors: &[Monitor]) -> (Vec<Stage>, bool) {
    let cfg = home.settings();
    let (mut stages, mut retry) = (Vec::new(), false);
    for (i, m) in monitors.iter().enumerate() {
        let name = wall_name(&cfg, i);
        let seed = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos());
        // On error the desktop says why: nobody would think of looking in a log.
        let scene = match library::open(&home.walls(), &name, (m.area.w, m.area.h), seed) {
            Ok(s) => s,
            Err(e) => {
                home.log(&format!("monitor {}: {name}: {e}", i + 1));
                notice(&e, m)
            }
        };
        let Some(wall) = Wall::attach(m.area) else {
            home.log(&format!("monitor {}: desktop not ready", i + 1));
            retry = true;
            continue;
        };
        let (w, h) = scene.size();
        let note = scene.note();
        home.log(&format!("monitor {}: {name} {w}x{h} -> {:?} ({}) {note}", i + 1, scene.dest(), wall.layout));
        let now = Instant::now();
        stages.push(Stage {
            monitor: *m,
            wall,
            px: vec![0; w * h],
            scene,
            next: now,
            drawn: now,
            paused: false,
            was_down: false,
        });
    }
    (stages, retry)
}

/// Leaves a shader that cannot be stopped behind, by starting over in a new process.
/// That one waits until this one is gone, and knows which file not to run.
fn start_over(home: &Home, stats: bool, frozen: String) -> ! {
    home.log("restarting to get rid of a shader that does not finish");
    let mut next = std::process::Command::new(std::env::current_exe().unwrap_or_default());
    next.arg("--home").arg(&home.0).args(stats.then_some("--log")).env(shader::FROZEN_VAR, frozen);
    if let Err(e) = next.spawn() {
        home.log(&format!("cannot restart: {e}"));
        desktop::restore_wallpaper();
    }
    // Nothing is cleaned up on purpose: that would wait for the shader.
    std::process::exit(1)
}

fn run(home: &Home, stop: HANDLE, stats: bool) {
    let start = Instant::now();
    let mut now_stamp = stamp(home);
    let (mut stages, mut retry) = build(home, &now_stamp.monitors);
    let (mut check, mut report) = (Instant::now(), Instant::now());
    let (mut frames, mut work) = (0u32, Duration::ZERO);

    loop {
        if let Some(frozen) = shader::runaway() {
            start_over(home, stats, frozen);
        }
        // Wake for the next frame, or four times a second to look around.
        let due = stages.iter().filter(|s| !s.paused).map(|s| s.next).min();
        let wait = due
            .map_or(Duration::MAX, |d| d.saturating_duration_since(Instant::now()))
            .min(Duration::from_millis(250));
        if unsafe { WaitForSingleObject(stop, wait.as_millis() as u32) } != WAIT_TIMEOUT {
            break;
        }
        desktop::pump_messages();

        if check.elapsed() >= Duration::from_secs(1) {
            check = Instant::now();
            let s = stamp(home);
            let lost = stages.iter().any(|s| !s.wall.alive());
            if s != now_stamp || lost || retry {
                now_stamp = s;
                stages.clear();
                desktop::restore_wallpaper();
                (stages, retry) = build(home, &now_stamp.monitors);
            }
            let windows = desktop::windows();
            for s in &mut stages {
                s.paused = desktop::covered(&s.monitor, &windows);
            }
        }
        if stats && report.elapsed() >= Duration::from_secs(5) {
            let each = work.as_secs_f32() * 1000.0 / frames.max(1) as f32;
            let paused = stages.iter().filter(|s| s.paused).count();
            let fps = frames as f32 / report.elapsed().as_secs_f32();
            home.log(&format!("fps {fps:.1} work {each:.2}ms paused {paused}/{}", stages.len()));
            (frames, work, report) = (0, Duration::ZERO, Instant::now());
        }

        for s in stages.iter_mut().filter(|s| !s.paused) {
            let now = Instant::now();
            // Still pictures get redrawn now and then in case something wiped them.
            let refresh = s.drawn.elapsed() > Duration::from_secs(5);
            if now < s.next && !refresh {
                continue;
            }
            let mut changed = refresh;
            if now >= s.next {
                let down = desktop::pressing_desktop(s.monitor.area);
                let input = Input {
                    ms: start.elapsed().as_secs_f32() * 1000.0,
                    mouse: desktop::mouse(s.monitor.area),
                    clicked: down && !s.was_down,
                    late: now.saturating_duration_since(s.next),
                };
                s.was_down = down;
                let t = s.scene.frame(&input, &mut s.px);
                if let Some(why) = s.scene.failed() {
                    home.log(why);
                    s.scene = notice(why, &s.monitor);
                    s.px = vec![0; s.scene.size().0 * s.scene.size().1];
                    s.next = now;
                    continue;
                }
                changed |= t.changed;
                s.next = (s.next + t.wait).max(now); // late frames are dropped, not chased
            }
            if changed {
                s.wall.present(&s.px, s.scene.size(), s.scene.dest(), s.scene.smooth(), s.scene.background());
                s.drawn = now;
                frames += 1;
                work += now.elapsed();
            }
        }
    }
    drop(stages);
    desktop::restore_wallpaper();
    home.log("stopped");
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    if let Some(i) = args.iter().position(|a| a == "--home") {
        if i + 1 >= args.len() {
            fail("--home needs a folder");
        }
        dir = PathBuf::from(args.remove(i + 1));
        args.remove(i);
    }
    let stats = args.iter().any(|a| a == "--log");
    args.retain(|a| a != "--log");
    let home = Home(dir);

    let only_one = || unsafe {
        let h = CreateEventW(null(), 1, 0, wide("Local\\MeowpaperStop").as_ptr());
        (h, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    let (mut stop, mut running) = only_one();
    // After `start_over` the old process needs a moment to go away.
    let patience = Instant::now() + Duration::from_secs(10);
    while running && std::env::var_os(shader::FROZEN_VAR).is_some() && Instant::now() < patience {
        unsafe { CloseHandle(stop) };
        std::thread::sleep(Duration::from_millis(50));
        (stop, running) = only_one();
    }

    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let import = |p: &str| {
        let r = library::import(&home.walls(), Path::new(p)).and_then(|n| home.choose(&n).map(|_| n));
        match r {
            Ok(n) => n,
            Err(e) => fail(&e),
        }
    };
    match words[..] {
        [] => {}
        ["stop"] => {
            if running {
                unsafe { SetEvent(stop) };
            }
            return;
        }
        ["list"] => return say(&library::list(&home.walls()).join("\n")),
        ["use", name] => {
            // Open it once so a typo or a broken file is reported here, not in a log.
            if let Err(e) = library::open(&home.walls(), name, (640, 360), 1).map(drop).and_then(|_| home.choose(name)) {
                fail(&e);
            }
            return say(&format!("now using {name}"));
        }
        ["import", path] => return say(&format!("imported as {}", import(path))),
        // A file dropped onto the exe: import it, then start if needed.
        [path] if Path::new(path).exists() => {
            import(path);
            if running {
                return;
            }
        }
        _ => return say(HELP),
    }
    if stop.is_null() || running {
        fail("meowpaper is already running (meowpaper stop)");
    }
    run(&home, stop, stats);
}
