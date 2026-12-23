<div align="center">

![Two glitchy blue cat eyes looking around and blinking above the word MEOWPAPER](docs/banner.gif)

**Your desktop is watching you back.**

A tiny live wallpaper player for Windows. One folder is one wallpaper.

![License: MIT](https://img.shields.io/badge/license-MIT-46d6ff?style=flat-square)
![Written in Rust](https://img.shields.io/badge/written_in-Rust-ff5caa?style=flat-square)
![Windows 11](https://img.shields.io/badge/Windows-11-b6f03c?style=flat-square)
![Exe size: about 1.2 MB](https://img.shields.io/badge/exe-about_1.2_MB-ffb830?style=flat-square)

**English** · [繁體中文](README.zh-TW.md)

</div>

## Why

We wanted a cat living behind the desktop icons, without a web browser running underneath to draw it.

- **Tiny.** One exe of about 1.2 MB. Pictures and Shasha use a few MB of memory. Videos need more, see [below](#good-to-know).
- **Polite.** It stops drawing on any monitor that a window is covering.
- **Sharp.** Pixel art is scaled by whole numbers, so it never blurs.
- **Quiet.** No installer, no account, no network access.
- **Yours.** Drop a picture or an MP4 onto the exe and it becomes your wallpaper.

## Meet the residents

### Shasha

Her eyes follow your mouse. Click the desktop and she blinks. Leave the mouse alone for four seconds
and she gets bored and looks around. Change her eyes, noise and light in `walls/shasha/wall.ini`, and she
changes within a second.

![Shasha in blue, green, amber and pink](docs/colors.gif)

### window-cat

Sits on the sill at night and swings its tail. It is one picture and a few lines of text, so it is a good one to copy.

![A black cat on a window sill in front of a city at night](docs/window-cat.gif)

<details>
<summary>What it looks like on a real desktop</summary>

![Shasha behind the desktop icons in Windows 11](docs/shasha.png)

</details>

## Quick start

There is no download yet. With [Rust](https://rustup.rs) installed, run this in the project folder:

```powershell
cargo build --release
copy target\release\meowpaper.exe .
.\meowpaper
```

Keep `meowpaper.exe`, `meowpaper.ini` and the `walls` folder together.

| Command | What it does |
|---|---|
| `meowpaper` | start |
| `meowpaper list` | show what is in the `walls` folder |
| `meowpaper use NAME` | switch wallpaper |
| `meowpaper import PATH` | copy in a picture, a video or a folder of frames, and use it |
| `meowpaper stop` | stop and bring your normal wallpaper back |

To start it with Windows, put a shortcut to it in the folder that `shell:startup` opens.

## Make your own

**No code:** make a folder in `walls` and put a picture in it. That is already a wallpaper.
PNG, JPEG, GIF, WebP and BMP work. Several pictures in one folder play in order, with `2.png` before `10.png`.

**A video:** put an MP4 in the folder instead, or run `meowpaper import clip.mp4`. It loops, without sound.

**A little text:** add a `wall.ini`. This is all of window-cat:

```ini
type = sheet
file = sheet.png
cols = 4
rows = 3
fps = 6
```

<details>
<summary>Every setting</summary>

All of them are optional.

| Key | Values | Default |
|---|---|---|
| `type` | `image` (also GIF/WebP), `video`, `frames`, `sheet`, `shasha` | guessed |
| `file` | picture or video inside this folder | first one, videos before pictures |
| `fit` | `cover`, `contain`, `stretch`, `center` | `cover` |
| `scale` | `pixel`, `smooth` | `pixel` up to 400 px wide |
| `background` | `#rrggbb` | black |
| `fps` | 0.1 to 60, for `frames` and `sheet` | 8 |
| `cols`, `rows`, `count` | grid of a `sheet` | 1, 1, all |

For a different wallpaper on the second monitor, set `wall.2 = NAME` in `meowpaper.ini`.

</details>

**Some Rust:** implement `Scene` and add it to `library::open`. A scene that slowly breathes blue:

```rust
struct Breathe;

impl Scene for Breathe {
    fn size(&self) -> (usize, usize) { (1, 1) }
    fn dest(&self) -> Rect { Rect { x: 0, y: 0, w: 1920, h: 1080 } }
    fn frame(&mut self, input: &Input, out: &mut [u32]) -> Tick {
        out[0] = ((input.ms / 900.0).sin() * 60.0 + 90.0) as u32; // 0x00RRGGBB
        Tick { changed: true, wait: Duration::from_millis(33) }
    }
}
```

To share a wallpaper, zip its folder.

## Good to know

**Can I use wallpapers from strangers?** Wallpapers are only data. Nothing in them is run, and `file` cannot
point outside the wallpaper's own folder. Pictures and videos still have to be decoded, videos by Windows itself, so the usual care applies.

**Windows warns me about it.** The exe is not signed. SmartScreen may warn, and Smart App Control blocks it.
Please don't turn that off just for a wallpaper. Skip meowpaper on that PC.

**Which videos work?** `.mp4`, `.m4v` and `.mov` files, decoded by Media Foundation, which is part of Windows.

| Video | |
|---|---|
| H.264, the usual kind (yuv420p) | works |
| HEVC, VP9, AV1 | works if Windows has the extension for it (Microsoft Store) |
| H.264 in 4:4:4 | does not work |
| Windows N | needs Microsoft's Media Feature Pack |

A file that cannot be played is refused on import, with the reason.

**How heavy is a video?** Measured with a 1280x800 screen on a virtual machine with 4 cores and no graphics card,
so the CPU did all the work:

| Wallpaper | CPU, of one core | Memory |
|---|---|---|
| Shasha | under 1% | 2 MB |
| 1080p, 30 fps | 17 to 48% | about 145 MB |
| 1080p, 60 fps | 57 to 69% | about 150 MB |
| 4K, 30 fps | 88 to 111% | about 350 MB |
| 1080p behind a maximised window | 0.3% | about 145 MB |

With a graphics card, the card does the decoding. When the PC is too busy, frames are dropped.

**What has been tested?** One Windows 11 virtual machine with one monitor. Decoding on a real graphics card was tested
on one NVIDIA card, but **not** as a wallpaper on a real desktop. There is code for several monitors, Windows 10,
Windows N and mixed DPI, but we have **not tested** those yet, or animated WebP, `.m4v`, `.mov`, HDR video, or AMD and
Intel graphics. If you try one, tell us how it went.

**What can't it do?** No shaders or sound. Large GIFs are drawn by the CPU.
It does not read Wallpaper Engine projects.

**What's next?** Shaders, so that you can write a moving wallpaper without Rust.

## License

[MIT](LICENSE), and that includes Shasha and window-cat. Use them, change them, sell them. Just keep the license notice.

<div align="center">

Made by **Souta** and **TeNNoSuKe** at Meowfia

</div>
