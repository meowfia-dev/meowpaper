<div align="center">

![兩隻藍色的故障貓眼在 MEOWPAPER 字樣上方東張西望、眨眼](docs/banner.gif)

**你的桌面也在看你。**

Windows 用的迷你動態桌布播放器。一個資料夾就是一張桌布。

![授權：MIT](https://img.shields.io/badge/license-MIT-46d6ff?style=flat-square)
![用 Rust 寫的](https://img.shields.io/badge/written_in-Rust-ff5caa?style=flat-square)
![Windows 11](https://img.shields.io/badge/Windows-11-b6f03c?style=flat-square)
![exe 約 1.4 MB](https://img.shields.io/badge/exe-about_1.4_MB-ffb830?style=flat-square)

[English](README.md) · **繁體中文**

</div>

## 為什麼做這個

我們想在桌面圖示後面養一隻貓，但不想為了畫牠，在底下偷偷開一個瀏覽器。

- **小**：一個約 1.4 MB 的 exe，放圖片或沙沙只吃幾 MB 記憶體，放影片會多一些，數字在[下面](#先知道比較好)。
- **識相**：哪個螢幕被視窗蓋滿，那個螢幕就停下來不畫。
- **銳利**：像素圖只用整數倍放大，不會糊。
- **安靜**：不用安裝、不用帳號、不連網。
- **是你的**：把圖、MP4 或 shader 拖到 exe 上，就變成你的桌布。

## 住戶介紹

### 沙沙

眼睛會跟著滑鼠跑，點一下桌面牠會眨眼。滑鼠放著四秒不動，牠就無聊到自己東張西望。
眼色、噪點和光線都在 `walls/shasha/wall.ini` 裡改，存檔後一秒內就會變。

![沙沙的藍、綠、琥珀、粉紅四種眼色](docs/colors.gif)

### 窗台貓（window-cat）

晚上坐在窗台上甩尾巴。牠只是一張圖加幾行字，想自己做的話，抄牠最快。

![夜晚的城市前，一隻黑貓坐在窗台上](docs/window-cat.gif)

### 壞訊號（bad-signal）

一隻貓想從收不到訊號的頻道連上你。滑鼠像磁鐵一樣會把畫面吸歪，點一下桌面牠就炸毛。
牠只有一個 shader 檔，可以玩的數字都放在最上面。

![雜訊螢幕上的霓虹貓臉，撕成藍色和粉紅色的碎條](docs/bad-signal.gif)

<details>
<summary>在真的桌面上長這樣</summary>

![沙沙待在 Windows 11 的桌面圖示後面](docs/shasha.png)

</details>

## 開始用

現在還沒有下載版。先裝好 [Rust](https://rustup.rs)，再到專案資料夾裡執行：

```powershell
cargo build --release
copy target\release\meowpaper.exe .
.\meowpaper
```

`meowpaper.exe`、`meowpaper.ini` 和 `walls` 資料夾要放在一起。

| 指令 | 做什麼 |
|---|---|
| `meowpaper` | 啟動 |
| `meowpaper list` | 看 `walls` 裡有哪些桌布 |
| `meowpaper use 名字` | 換桌布 |
| `meowpaper import 路徑` | 把一張圖、一支影片、一個 shader 或一整個資料夾的連續圖複製進來，並且換上 |
| `meowpaper stop` | 關掉，原本的桌布會回來 |

想要開機就啟動，把捷徑放進 `shell:startup` 打開的那個資料夾。

## 做自己的桌布

**不用寫程式**：在 `walls` 開一個資料夾，把圖丟進去，這樣就是一張桌布了。
PNG、JPEG、GIF、WebP、BMP 都可以。放很多張會照順序播，`2.png` 會排在 `10.png` 前面。

**放影片**：資料夾裡改放一支 MP4，或是執行 `meowpaper import 影片.mp4`。會一直循環，沒有聲音。

**寫 shader**：資料夾裡放一個 `.hlsl` 檔。只要寫一個函式，拿到位置，回傳顏色。這樣就是一張完整的桌布：

```hlsl
float3 wall(float2 pos)
{
    float2 p = pos / size;
    float glow = 0.02 / distance(pos / size.y, mouse / size.y);
    return float3(p.x, 0.3, p.y) * (0.6 + 0.4 * sin(time)) + glow;
}
```

| 可以用的 | 是什麼 |
|---|---|
| `pos` | 正在畫的那個像素，從左上角算 |
| `size` | 總共有幾個像素 |
| `mouse` | 滑鼠在哪，單位一樣是像素 |
| `time` | 秒數，每小時從頭算 |
| `click` | 離上次點桌面過了幾秒，沒點過是 3600 |
| `seed` | 0 到 1 的數字，每次啟動都不一樣 |

存檔後一秒內桌面就會變。寫錯的話，桌面上會直接寫第幾行、錯在哪。

**寫幾行字**：加一個 `wall.ini`。窗台貓全部就這樣：

```ini
type = sheet
file = sheet.png
cols = 4
rows = 3
fps = 6
```

<details>
<summary>全部的設定</summary>

每一項都可以不寫。

| 欄位 | 可以填 | 不寫的話 |
|---|---|---|
| `type` | `image`（含 GIF、WebP）、`video` 影片、`shader`、`frames` 連續圖、`sheet` 圖集、`shasha` | 自動判斷 |
| `file` | 這個資料夾裡的圖、影片或 shader | 第一個，先找 shader，再找影片，最後找圖 |
| `fit` | `cover` 填滿、`contain` 完整顯示、`stretch` 拉伸、`center` 置中 | `cover` |
| `scale` | `pixel` 像素、`smooth` 平滑 | 寬 400 px 以內用 `pixel` |
| `background` | `#rrggbb` | 黑色 |
| `fps` | 0.1 到 60，給 `frames`、`sheet` 和 `shader` 用 | 8，shader 是 30 |
| `pixel` | 1 到 64，shader 的一個像素佔螢幕幾個像素寬。越大越有顆粒感，也省力很多 | 1 |
| `cols`、`rows`、`count` | 圖集的欄數、列數、張數 | 1、1、全部 |

第二個螢幕想用不同的桌布，就在 `meowpaper.ini` 寫 `wall.2 = 名字`。

</details>

**會寫 Rust**：實作 `Scene`，再加進 `library::open` 就好，範例在[英文版](README.md#make-your-own)。

要分享桌布，把資料夾壓成 zip 就可以。

## 先知道比較好

**別人做的桌布可以用嗎？** 圖片和影片只是資料。shader 是一小段程式：它只能算顏色，沒有辦法開檔案或連網，
但寫壞的 shader 會讓顯示卡一直忙。它是純文字檔，用之前可以先打開看。`file` 指不到自己資料夾外面。
圖片、影片和 shader 都要經過解碼或編譯，有些是交給 Windows 做，平常該有的小心還是要有。

**shader 太重怎麼辦？** meowpaper 會自己降低幀率，讓畫圖最多只佔大約一半的時間。
一格畫超過 4 秒就放棄，把原因寫在桌面上，那個檔案要等你重新存檔才會再跑。
在真的顯示卡上，停不下來的 shader 可能會讓 Windows 重置驅動程式，螢幕黑一下。這個我們沒測過。

**Windows 跳警告？** exe 沒有簽章，SmartScreen 可能會警告，「智慧型應用程式控制」會直接擋掉。
請不要為了一張桌布關掉防護，那台電腦就先別用 meowpaper。

**哪些影片能播？** `.mp4`、`.m4v`、`.mov`，用 Windows 內建的 Media Foundation 解碼。

| 影片 | |
|---|---|
| 一般的 H.264（yuv420p） | 可以 |
| HEVC、VP9、AV1 | Windows 有裝對應的擴充功能就可以（Microsoft Store） |
| 4:4:4 的 H.264 | 不行 |
| Windows N 版 | 要先裝微軟的 Media Feature Pack |

不能播的檔案，匯入時就會擋下來，並告訴你原因。

**放影片會吃多少？** 在一台 4 核心、沒有顯示卡的虛擬機上量的，螢幕 1280x800，全部都是 CPU 在算：

| 桌布 | CPU（以一個核心計） | 記憶體 |
|---|---|---|
| 沙沙 | 不到 1% | 2 MB |
| 1080p、30 fps | 17 到 48% | 約 145 MB |
| 1080p、60 fps | 57 到 69% | 約 150 MB |
| 4K、30 fps | 88 到 111% | 約 350 MB |
| 1080p，被最大化的視窗蓋住 | 0.3% | 約 145 MB |

有顯示卡的話，解碼會交給顯示卡。電腦太忙的時候會跳格。

**那 shader 呢？** 同一台虛擬機上，壞訊號（`pixel = 3`、30 fps）用了一個核心的 6 到 31%、約 7 MB 記憶體，被最大化的視窗蓋住時是 0%。
改成 `pixel = 1`，沒有顯示卡時畫一格要 12 毫秒（1280x800）和 91 毫秒（4K），RTX 4090 是 4 毫秒和 14 毫秒。

**測過哪些？** 只有一台單螢幕的 Windows 11 虛擬機。影片和 shader 只在一張真的顯示卡（NVIDIA）上試過，
**還沒有**在真的桌面上當桌布跑過。多螢幕、Windows 10、Windows N、混用縮放比例的程式寫了，但**還沒測過**，
會動的 WebP、`.m4v`、`.mov`、HDR 影片、AMD 和 Intel 顯示卡也是。你試了的話，跟我們說結果。

**不能做什麼？** 沒有聲音。大張的 GIF 是用 CPU 畫的。shader 只能是單一個檔案，不能用貼圖和 `#include`。
Shadertoy 的程式是 GLSL，要改寫才能用。不能讀 Wallpaper Engine 的專案。

**接下來呢？** 做一個可以直接下載的 exe，不用裝 Rust 就能玩。

## 授權

[MIT](LICENSE)，沙沙、窗台貓和壞訊號也包含在內。要用、要改、要賣都可以，留著授權聲明就好。

<div align="center">

由 **Souta（創太）** 和 **TeNNoSuKe** 在 Meowfia 一起做的

</div>
