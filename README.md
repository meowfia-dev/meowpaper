<div align="center">

![Two glitchy blue cat eyes looking around and blinking above the word MEOWPAPER](docs/banner.gif)

**Your desktop is watching you back.**

A tiny live wallpaper player for Windows. One folder is one wallpaper.

![License: MIT](https://img.shields.io/badge/license-MIT-46d6ff?style=flat-square)
![Written in Rust](https://img.shields.io/badge/written_in-Rust-ff5caa?style=flat-square)
![Windows 11](https://img.shields.io/badge/Windows-11-b6f03c?style=flat-square)
![Exe size: about 1.4 MB](https://img.shields.io/badge/exe-about_1.4_MB-ffb830?style=flat-square)

**English** · [繁體中文](README.zh-TW.md)

</div>

## Why

We wanted a cat living behind the desktop icons, without a web browser running underneath to draw it.

- **Tiny.** One exe of about 1.4 MB. Pictures and Shasha use a few MB of memory. Videos need more, see [below](#good-to-know).
- **Polite.** It stops drawing on any monitor that a window is covering.
- **Sharp.** Pixel art is scaled by whole numbers, so it never blurs.
- **Quiet.** No installer, no account, no network access.
- **Yours.** Drop a picture, an MP4 or a shader onto the exe and it becomes your wallpaper.

## Meet the residents

### Shasha

Her eyes follow your mouse. Click the desktop and she blinks. Leave the mouse alone for four seconds
and she gets bored and looks around. Change her eyes, noise and light in `walls/shasha/wall.ini`, and she
changes within a second.

![Shasha in blue, green, amber and pink](docs/colors.gif)

### window-cat

Sits on the sill at night and swings its tail. It is one picture and a few lines of text, so it is a good one to copy.

![A black cat on a window sill in front of a city at night](docs/window-cat.gif)

### bad-signal

A cat trying to reach you on a dead channel. The mouse bends the picture like a magnet, and a click upsets it.
It is one shader file, with the knobs to play with at the top.

![A neon cat face on a noisy screen, tearing into blue and pink strips](docs/bad-signal.gif)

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
| `meowpaper import PATH` | copy in a picture, a video, a shader or a folder of frames, and use it |
| `meowpaper stop` | stop and bring your normal wallpaper back |

To start it with Windows, put a shortcut to it in the folder that `shell:startup` opens.

## Make your own

**No code:** make a folder in `walls` and put a picture in it. That is already a wallpaper.
PNG, JPEG, GIF, WebP and BMP work. Several pictures in one folder play in order, with `2.png` before `10.png`.

**A video:** put an MP4 in the folder instead, or run `meowpaper import clip.mp4`. It loops, without sound.

**A shader:** put an `.hlsl` file in the folder. You write one function, which gets a position and returns a colour.
This is a whole wallpaper:

```hlsl
float3 wall(float2 pos)
{
    float2 p = pos / size;
    float glow = 0.02 / distance(pos / size.y, mouse / size.y);
    return float3(p.x, 0.3, p.y) * (0.6 + 0.4 * sin(time)) + glow;
}
```

| You can use | What it is |
|---|---|
| `pos` | the pixel being drawn, from the top left |
| `size` | how many pixels there are |
| `mouse` | where the mouse is, in the same pixels |
| `time` | seconds, starting again every hour |
| `click` | seconds since the desktop was last clicked, 3600 if it never was |
| `seed` | a number from 0 to 1, different every time it starts |

Save the file and the desktop changes within a second. If there is a mistake, the desktop shows the line and what is wrong with it.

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
| `type` | `image` (also GIF/WebP), `video`, `shader`, `frames`, `sheet`, `shasha` | guessed |
| `file` | picture, video or shader inside this folder | first one: shaders, then videos, then pictures |
| `fit` | `cover`, `contain`, `stretch`, `center` | `cover` |
| `scale` | `pixel`, `smooth` | `pixel` up to 400 px wide |
| `background` | `#rrggbb` | black |
| `fps` | 0.1 to 60, for `frames`, `sheet` and `shader` | 8, or 30 for a shader |
| `pixel` | 1 to 64, how many screen pixels wide one shader pixel is. Bigger is blockier and much lighter | 1 |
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

**Can I use wallpapers from strangers?** Pictures and videos are only data. A shader is a small program: it can only work out
colours and has no way to open files or go online, but a badly written one can keep your graphics card busy. You can read it first, it is a text file.
`file` cannot point outside the wallpaper's own folder. Pictures, videos and shaders all go through decoders and compilers, some of them part of Windows, so the usual care applies.

**What if a shader is too heavy?** meowpaper lowers its frame rate, so that drawing takes at most about half of the time.
If one frame takes more than 4 seconds, it gives up, says so on the desktop, and leaves that file alone until you save it again.
On a real graphics card, a shader that never ends may make the screen go black for a moment while Windows resets the driver. We have not tested that.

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

**And a shader?** On that same machine, bad-signal (`pixel = 3`, 30 fps) used 6 to 31% of one core and about 7 MB, and 0% behind a
maximised window. With `pixel = 1`, one frame of it took 12 ms at 1280x800 and 91 ms at 4K without a graphics card. On an RTX 4090 it took 4 ms and 14 ms.

**What has been tested?** One Windows 11 virtual machine with one monitor. Videos and shaders were tried on one real
graphics card (NVIDIA), but **not** as a wallpaper on a real desktop. There is code for several monitors, Windows 10,
Windows N and mixed DPI, but we have **not tested** those yet, or animated WebP, `.m4v`, `.mov`, HDR video, or AMD and
Intel graphics. If you try one, tell us how it went.

**What can't it do?** No sound. Large GIFs are drawn by the CPU. A shader is one file: no textures and no `#include`.
Shadertoy code is GLSL and has to be rewritten. It does not read Wallpaper Engine projects.

**What's next?** A ready-made exe, so that you do not need Rust to try it.

## License

[MIT](LICENSE), and that includes Shasha, window-cat and bad-signal. Use them, change them, sell them. Just keep the license notice.

<div align="center">

Made by **Souta** and **TeNNoSuKe** at Meowfia

</div>
