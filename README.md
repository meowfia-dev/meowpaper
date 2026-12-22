# meowpaper

A tiny live wallpaper player for Windows. One folder is one wallpaper.

[繁體中文](#繁體中文)

![Shasha on the desktop](docs/shasha.png)

- Pictures, animated GIF and WebP, numbered frames, sprite sheets
- Pixel art stays sharp: whole-number scaling, no blur
- Pauses on any monitor that a window is covering
- No browser inside, no installer, no network access. One exe of about 1.2 MB
- Comes with **Shasha**, glitchy cat eyes that follow your mouse, and **window-cat**

## Use

Keep `meowpaper.exe`, `meowpaper.ini` and the `walls` folder together, then:

```
meowpaper                 start
meowpaper stop            stop and bring the normal wallpaper back
meowpaper list            show what is in the walls folder
meowpaper use NAME        switch wallpaper
meowpaper import PATH     copy a picture or a folder of frames into walls and use it
```

Or drop a picture onto `meowpaper.exe`. Changes show up within about a second, no restart.

To start it with Windows, put a shortcut to it in the folder that `shell:startup` opens.

## Make a wallpaper

Make a folder in `walls` and put a picture in it. That is already a wallpaper.
Several pictures in one folder play in order (`2.png` before `10.png`).

Add a `wall.ini` for more control. Every line is optional:

| Key | Values | Default |
|---|---|---|
| `type` | `image` (also GIF/WebP), `frames`, `sheet`, `shasha` | guessed |
| `file` | picture inside this folder | first one |
| `fit` | `cover`, `contain`, `stretch`, `center` | `cover` |
| `scale` | `pixel`, `smooth` | `pixel` up to 400 px wide |
| `background` | `#rrggbb` | black |
| `fps` | 0.1 to 60, for `frames` and `sheet` | 8 |
| `cols`, `rows`, `count` | grid of a `sheet` | 1, 1, all |

`walls/window-cat` is a working `sheet` example. To share a wallpaper, zip its folder.

For a different wallpaper per monitor, set `wall.2 = NAME` in `meowpaper.ini`.

## Is it safe to use wallpapers from strangers?

Wallpapers are only data. Nothing in them is run, and `file` cannot point outside
the wallpaper's own folder. They are still decoded as pictures, so the usual care applies.

## Known limits

- The exe is not signed. SmartScreen may warn, and Smart App Control blocks it.
  You do not need to turn that off for this: skip meowpaper on such a PC.
- Tested on one Windows 11 PC (a virtual machine) with one monitor.
  Several monitors, Windows 10 and mixed DPI are written for but **not tested yet**.
- No video, no shaders, no sound. Large GIFs are drawn by the CPU.
- It does not read Wallpaper Engine projects.

## Build

```
cargo build --release
```

Then copy `target/release/meowpaper.exe` next to `meowpaper.ini`, or run it with `--home .`

New kinds of wallpaper in Rust: implement `Scene` (`src/scene.rs`) and add it to `library::open`.

## License

MIT, including the bundled wallpapers. Made by Souta and Xiaotian at Meowfia.

---

## 繁體中文

Windows 用的迷你動態桌布播放器。一個資料夾就是一張桌布。

- 支援圖片、GIF、會動的 WebP、連續圖、像素圖集
- 像素圖只用整數倍放大，不會糊
- 哪個螢幕被視窗蓋滿，那個螢幕就暫停
- 沒塞瀏覽器、不用安裝、不連網，一個約 1.2 MB 的 exe
- 內建**沙沙**（會跟著滑鼠看的故障貓眼）和**窗台貓**

**開始用**：`meowpaper.exe`、`meowpaper.ini`、`walls` 放在一起，執行 `meowpaper`。
想用自己的圖，直接把圖拖到 `meowpaper.exe` 上，或用 `meowpaper import 路徑`。
換桌布用 `meowpaper use 名字`，關掉用 `meowpaper stop`。

**做桌布**：在 `walls` 開一個資料夾，把圖丟進去就好，放很多張會照順序播。
要細調再加 `wall.ini`，欄位看上面的表。要分享就把資料夾壓成 zip。

**還要知道的事**：exe 沒有簽章，SmartScreen 可能會警告，「智慧型應用程式控制」會直接擋掉，
不用為了它關防護。目前只在一台單螢幕的 Windows 11 虛擬機測過，
多螢幕、Windows 10、混用縮放比例都還沒測。還不支援影片和 shader。
