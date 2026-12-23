//! Shasha: a pair of glitchy pixel cat eyes that watch the mouse and blink when clicked.
use crate::ini::Ini;
use crate::scene::{Input, Rect, Rng, Scene, Tick};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    noise: f32,
    light: f32,
    color: [f32; 3],
    fps: f32,
}

impl Look {
    fn read(ini: &Ini) -> Look {
        let color = match ini.get("color") {
            Some("green") => [182.0, 240.0, 60.0],
            Some("amber") => [255.0, 184.0, 48.0],
            Some("pink") | Some("red") => [255.0, 92.0, 170.0],
            _ => ini.rgb("color").map_or([70.0, 214.0, 255.0], |c| c.map(f32::from)),
        };
        Look {
            noise: ini.num("noise", 48.0, 0.0, 100.0) / 100.0,
            light: ini.num("light", 77.0, 0.0, 100.0) / 100.0,
            color,
            fps: ini.num("fps", 30.0, 1.0, 60.0),
        }
    }
}

/// The eyes take about 80% of the screen width. Returns (canvas width, height, scale).
fn canvas(w: i32, h: i32) -> (usize, usize, i32) {
    let k = (w / 300).min(h / 150).max(1);
    let up = |v: i32| ((v + k - 1) / k).max(32) as usize;
    (up(w), up(h), k)
}

const BAYER: [f32; 16] = [
    0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.,
];

struct Block {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    shift: i32,
}

pub struct Shasha {
    w: usize,
    h: usize,
    dest: Rect,
    cfg: Look,
    src: Vec<[f32; 3]>,
    shifts: Vec<i32>,
    blocks: Vec<Block>,
    rng: Rng,
    look: (f32, f32),
    last_mouse: (f32, f32),
    last_move: f32,
    pupil: f32,
    open: f32,
    blink_at: f32,
    blink_t: f32,
    glitch_at: f32,
}

impl Shasha {
    pub fn new((sw, sh): (i32, i32), ini: &Ini, seed: u32) -> Self {
        let (w, h, k) = canvas(sw, sh);
        let (dw, dh) = (w as i32 * k, h as i32 * k);
        Shasha {
            w,
            h,
            dest: Rect { x: (sw - dw) / 2, y: (sh - dh) / 2, w: dw, h: dh },
            cfg: Look::read(ini),
            src: vec![[0.0; 3]; w * h],
            shifts: vec![0; h],
            blocks: Vec::new(),
            rng: Rng::new(seed),
            look: (0.0, 0.0),
            last_mouse: (0.0, 0.0),
            last_move: -1e9,
            pupil: 0.3,
            open: 1.0,
            blink_at: 2500.0,
            blink_t: -1e9,
            glitch_at: 0.0,
        }
    }

    fn animate(&mut self, i: &Input) {
        let cfg = self.cfg;
        if i.mouse != self.last_mouse {
            self.last_mouse = i.mouse;
            self.last_move = i.ms;
        }
        // Bored after 4 seconds without mouse movement: look around.
        let target = if i.ms - self.last_move > 4000.0 {
            ((i.ms / 1700.0).sin() * 0.6, (i.ms / 2300.0).sin() * 0.3)
        } else {
            i.mouse
        };
        self.look.0 += (target.0 - self.look.0) * 0.18;
        self.look.1 += (target.1 - self.look.1) * 0.18;
        self.pupil += ((1.0 - cfg.light) - self.pupil) * 0.12;
        if i.clicked {
            self.blink_t = i.ms;
        }
        if i.ms > self.blink_at {
            self.blink_t = i.ms;
            self.blink_at = i.ms + 2500.0 + self.rng.f() * 4500.0;
        }
        let bt = (i.ms - self.blink_t) / 240.0;
        self.open = if (0.0..1.0).contains(&bt) { (1.0 - bt * 2.0).abs().max(0.04) } else { 1.0 };
        if i.ms > self.glitch_at {
            self.new_glitch(cfg.noise);
            self.glitch_at = i.ms + 90.0 + self.rng.f() * 200.0;
        }
    }

    fn draw_eyes(&mut self, col: [f32; 3]) {
        let (mx, my) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        for y in 0..self.h {
            for x in 0..self.w {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let side = if fx < mx { -1.0 } else { 1.0 };
                let ex = fx - (mx + side * 52.0);
                let dy = fy - my;
                let u = ex * side / 43.0;
                let mut c = [9.0, 9.0, 14.0];
                if u.abs() < 1.0 {
                    let yy = dy + u * 7.0;
                    let curve = 1.0 - u * u;
                    let top = -31.0 * curve.powf(0.62) * self.open;
                    let bot = 27.0 * curve.powf(0.8) * self.open;
                    if yy > top && yy < bot {
                        c = self.iris(x, y, ex, dy, yy - top, col);
                    } else if yy > top - 3.0 && yy < bot + 2.0 {
                        c = [38.0, 36.0, 54.0];
                    }
                }
                self.src[y * self.w + x] = c;
            }
        }
    }

    fn iris(&self, x: usize, y: usize, ex: f32, dy: f32, lid: f32, col: [f32; 3]) -> [f32; 3] {
        let (ix, iy) = (ex - self.look.0 * 11.0, dy - self.look.1 * 8.0);
        if (ix + 9.0).hypot(iy + 12.0) < 4.2 || (ix - 8.0).hypot(iy - 10.0) < 1.9 {
            return [245.0, 250.0, 255.0];
        }
        let t = iy.abs() / 27.0;
        let slit = if t < 1.0 {
            (3.0 + self.pupil * 20.0) * (1.0 - t * t).powf(0.5 + (1.0 - self.pupil) * 0.6)
        } else {
            0.0
        };
        if ix.abs() < slit {
            return [5.0, 4.0, 9.0];
        }
        let d = ix.hypot(iy) / 42.0;
        let dither = (BAYER[(y & 3) * 4 + (x & 3)] / 16.0 - 0.5) * 0.16;
        let a = iy.atan2(ix);
        let fiber = (a * 23.0).sin() * 0.05 + (a * 41.0 + 2.0).sin() * 0.04;
        let mut v = 1.08 - d * 0.72 + fiber + dither;
        if lid < 5.0 {
            v *= 0.45; // shadow under the upper lid
        }
        v = (v.clamp(0.12, 1.1) * 6.0).round() / 6.0;
        col.map(|k| (k * v).min(255.0))
    }

    fn new_glitch(&mut self, n: f32) {
        let (w, h) = (self.w as f32, self.h as f32);
        self.shifts.fill(0);
        self.blocks.clear();
        let bands = (n * n * 14.0 * h / 120.0).round() as usize;
        for _ in 0..bands {
            let y = (self.rng.f() * h) as usize;
            let len = (1.0 + self.rng.f() * (3.0 + n * 9.0)) as usize;
            let s = ((self.rng.f() - 0.5) * n * n * 70.0) as i32;
            let end = (y + len).min(self.h);
            self.shifts[y.min(end)..end].fill(s);
        }
        if n > 0.45 {
            let count = ((n - 0.45) * 22.0 * w * h / 28800.0).ceil() as usize;
            for _ in 0..count {
                self.blocks.push(Block {
                    x: (self.rng.f() * (w - 24.0)) as i32,
                    y: (self.rng.f() * (h - 10.0)) as i32,
                    w: (8.0 + self.rng.f() * 16.0) as i32,
                    h: (3.0 + self.rng.f() * 7.0) as i32,
                    shift: ((self.rng.f() - 0.5) * 60.0) as i32,
                });
            }
        }
    }

    fn composite(&mut self, n: f32, col: [f32; 3], out: &mut [u32]) {
        let w = self.w as i32;
        let split = (n * n * 9.0).round() as i32;
        for y in 0..self.h {
            let row = y * self.w;
            let line = if n > 0.0 && y & 1 == 1 { 1.0 - n * 0.25 } else { 1.0 };
            for x in 0..w {
                let mut sx = x + self.shifts[y];
                for b in &self.blocks {
                    if x >= b.x && x < b.x + b.w && y as i32 >= b.y && (y as i32) < b.y + b.h {
                        sx += b.shift;
                    }
                }
                let at = |x: i32| self.src[row + x.rem_euclid(w) as usize];
                let grain = (self.rng.f() - 0.5) * n * 210.0;
                let mut c = [
                    at(sx - split)[0] + grain,
                    at(sx)[1] + grain,
                    at(sx + split)[2] + grain,
                ];
                if self.rng.f() < n * n * 0.22 {
                    let m = self.rng.f();
                    c = col.map(|k| k * m);
                }
                let [r, g, b] = c.map(|k| (k * line).clamp(0.0, 255.0) as u32);
                out[row + x as usize] = r << 16 | g << 8 | b;
            }
        }
    }
}

impl Scene for Shasha {
    fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }

    fn dest(&self) -> Rect {
        self.dest
    }

    fn frame(&mut self, input: &Input, out: &mut [u32]) -> Tick {
        let cfg = self.cfg;
        self.animate(input);
        self.draw_eyes(cfg.color);
        self.composite(cfg.noise, cfg.color, out);
        Tick { changed: true, wait: Duration::from_secs_f32(1.0 / cfg.fps) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Shasha, ms: f32, mouse: (f32, f32), clicked: bool, noise: f32) -> Vec<u32> {
        s.cfg.noise = noise;
        let mut out = vec![0; s.w * s.h];
        s.frame(&Input { ms, mouse, clicked, late: Duration::ZERO }, &mut out);
        out
    }
    fn bright(px: &[u32]) -> usize {
        px.iter().filter(|p| **p & 0xff > 100).count()
    }

    #[test]
    fn click_blinks_then_reopens() {
        let mut s = Shasha::new((320, 200), &Ini::default(), 7);
        let before = bright(&run(&mut s, 10.0, (0.0, 0.0), false, 0.0));
        run(&mut s, 100.0, (0.0, 0.0), true, 0.0);
        let shut = bright(&run(&mut s, 220.0, (0.0, 0.0), false, 0.0));
        let after = bright(&run(&mut s, 400.0, (0.0, 0.0), false, 0.0));
        assert!(before > 1000 && shut < before / 5, "{before} {shut}");
        assert!(after > before * 8 / 10, "{before} {after}");
    }

    #[test]
    fn eyes_follow_mouse() {
        let mut s = Shasha::new((320, 200), &Ini::default(), 7);
        for i in 0..40 {
            run(&mut s, i as f32 * 33.0, (1.0, -1.0), false, 0.0);
        }
        assert!(s.look.0 > 0.9 && s.look.1 < -0.9, "{:?}", s.look);
    }

    #[test]
    fn any_size_and_full_noise_do_not_panic() {
        for (w, h) in [(20, 20), (320, 200), (641, 271), (120, 300), (2560, 1440)] {
            let mut s = Shasha::new((w, h), &Ini::default(), 3);
            for i in 0..60 {
                run(&mut s, i as f32 * 100.0, (0.3, 0.2), i % 9 == 0, 1.0);
            }
        }
    }

    #[test]
    fn reads_settings() {
        let l = Look::read(&Ini::parse("noise=150\nlight=20\ncolor=#010203\nfps=0"));
        assert_eq!(l, Look { noise: 1.0, light: 0.2, color: [1.0, 2.0, 3.0], fps: 1.0 });
    }
}
