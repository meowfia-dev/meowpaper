use std::time::Duration;

/// What a scene gets each frame. Mouse is -1..1 with 0 at the centre of its monitor.
pub struct Input {
    pub ms: f32,
    pub mouse: (f32, f32),
    pub clicked: bool,
    /// how far behind schedule this frame is
    pub late: Duration,
}

/// What a scene says after a frame.
pub struct Tick {
    /// false = the picture is the same as last time, nothing to draw
    pub changed: bool,
    /// how long until the next frame
    pub wait: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// One kind of wallpaper. Implement this to add a new one, then add it to `library::open`.
pub trait Scene {
    /// Canvas size in pixels. Must not change during the scene's life.
    fn size(&self) -> (usize, usize);
    /// Where the canvas lands on the monitor (0,0 = its top left corner).
    fn dest(&self) -> Rect;
    /// Blend when stretching? Pixel art says no.
    fn smooth(&self) -> bool {
        false
    }
    /// Colour of whatever `dest` leaves uncovered, 0x00RRGGBB.
    fn background(&self) -> u32 {
        0
    }
    /// Anything worth a word in the log.
    fn note(&self) -> &str {
        ""
    }
    /// Why this scene cannot go on, if it cannot. It is then replaced by a page saying so.
    fn failed(&self) -> Option<&str> {
        None
    }
    /// Draw into `out`, 0x00RRGGBB, row by row.
    fn frame(&mut self, input: &Input, out: &mut [u32]) -> Tick;
}

pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed | 1)
    }
    /// 0..1
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}
