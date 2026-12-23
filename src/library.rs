//! The `walls` folder: finding, opening and importing wallpapers.
//!
//! Wallpapers come from strangers, so they are only ever data: nothing in them is run,
//! and `file =` cannot point outside the wallpaper's own folder.
use crate::ini::Ini;
use crate::media::Media;
use crate::scene::Scene;
use crate::shasha::Shasha;
use crate::video::Video;
use std::fs;
use std::path::{Component, Path, PathBuf};

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const VIDEOS: [&str; 3] = ["mp4", "m4v", "mov"];

fn has_ending(p: &Path, endings: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| endings.contains(&e.to_ascii_lowercase().as_str()))
}
fn is_picture(p: &Path) -> bool {
    has_ending(p, &PICTURES)
}
fn is_video(p: &Path) -> bool {
    has_ending(p, &VIDEOS)
}
fn is_media(p: &Path) -> bool {
    is_picture(p) || is_video(p)
}

fn plain_name(name: &str) -> bool {
    let mut c = Path::new(name).components();
    matches!((c.next(), c.next()), (Some(Component::Normal(_)), None)) && !name.contains(':')
}

/// `rel` inside `dir`, refusing absolute paths, `..`, network paths and links leading out.
fn inside(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let ok = !rel.contains(':')
        && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !ok {
        return Err(format!("'{rel}' points outside the wallpaper folder"));
    }
    let full = dir.join(rel).canonicalize().map_err(|e| format!("'{rel}': {e}"))?;
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    if full.starts_with(root) { Ok(full) } else { Err(format!("'{rel}' points outside the wallpaper folder")) }
}

/// Compare so that frame2 comes before frame10.
fn natural(p: &Path) -> Vec<(u64, String)> {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut out = vec![(0u64, String::new())];
    let mut digits = false;
    for c in name.chars() {
        if let Some(d) = c.to_digit(10) {
            if !digits {
                out.push((0, String::new()));
            }
            let n = &mut out.last_mut().unwrap().0;
            *n = n.saturating_mul(10).saturating_add(d as u64);
        } else {
            out.last_mut().unwrap().1.push(c);
        }
        digits = c.is_ascii_digit();
    }
    out
}

fn files(dir: &Path, wanted: fn(&Path) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && wanted(p))
        .collect();
    v.sort_by_key(|p| natural(p));
    Ok(v)
}

/// Folder or bare file for this name.
fn locate(walls: &Path, name: &str) -> Result<PathBuf, String> {
    if !plain_name(name) {
        return Err(format!("'{name}' is not a wallpaper name"));
    }
    let p = walls.join(name);
    if p.is_dir() || (p.is_file() && is_media(&p)) {
        return Ok(p);
    }
    Err(format!("no wallpaper called '{name}'"))
}

/// The file whose changes should reload this wallpaper.
pub fn watch_file(walls: &Path, name: &str) -> PathBuf {
    let p = walls.join(name);
    if p.is_file() { p } else { p.join("wall.ini") }
}

pub fn list(walls: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(walls)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir() || is_media(&e.path()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// One file: a video, or else a picture.
fn single(path: &Path, ini: &Ini, screen: (i32, i32)) -> Result<Box<dyn Scene>, String> {
    Ok(if is_video(path) {
        Box::new(Video::open(path, ini, screen)?)
    } else {
        Box::new(Media::file(path, ini, screen)?)
    })
}

pub fn open(walls: &Path, name: &str, screen: (i32, i32), seed: u32) -> Result<Box<dyn Scene>, String> {
    let at = locate(walls, name)?;
    if at.is_file() {
        return single(&at, &Ini::default(), screen);
    }
    let ini = Ini::parse(&fs::read_to_string(at.join("wall.ini")).unwrap_or_default());
    let file = |wanted, what| match ini.get("file") {
        Some(f) => inside(&at, f),
        None => files(&at, wanted)?.into_iter().next().ok_or(format!("no {what} in this folder")),
    };
    Ok(match ini.get("type") {
        Some("shasha") => Box::new(Shasha::new(screen, &ini, seed)),
        Some("image") => Box::new(Media::file(&file(is_picture, "pictures")?, &ini, screen)?),
        Some("sheet") => Box::new(Media::sheet(&file(is_picture, "pictures")?, &ini, screen)?),
        Some("frames") => Box::new(Media::files(files(&at, is_picture)?, &ini, screen)?),
        Some("video") => Box::new(Video::open(&file(is_video, "videos")?, &ini, screen)?),
        Some(other) => return Err(format!("unknown type '{other}'")),
        None if ini.get("file").is_some() => single(&file(is_media, "")?, &ini, screen)?,
        // Nothing said: a video if there is one, one picture is a picture, several are frames.
        None => match (files(&at, is_video)?.first(), files(&at, is_picture)?) {
            (Some(v), _) => single(v, &ini, screen)?,
            (None, p) if p.len() > 1 => Box::new(Media::files(p, &ini, screen)?),
            (None, p) => single(p.first().ok_or("no pictures or videos in this folder")?, &ini, screen)?,
        },
    })
}

/// Copy a picture, a video or a folder into `walls`. Returns its new name.
pub fn import(walls: &Path, from: &Path) -> Result<String, String> {
    let e = |x: std::io::Error| x.to_string();
    let (found, stem) = if from.is_dir() {
        let mut f = files(from, is_media)?;
        let ini = from.join("wall.ini");
        if ini.is_file() {
            f.push(ini);
        }
        (f, from.file_name())
    } else if is_media(from) {
        (vec![from.to_path_buf()], from.file_stem())
    } else {
        let endings = [&PICTURES[..], &VIDEOS].concat().join(", ");
        return Err(format!("cannot import {} (use {endings})", from.display()));
    };
    if found.is_empty() {
        return Err(format!("no pictures or videos in {}", from.display()));
    }
    let base = stem.map_or("wall".into(), |s| s.to_string_lossy().into_owned());
    let mut name = base.clone();
    let mut n = 2;
    while walls.join(&name).exists() {
        name = format!("{base}-{n}");
        n += 1;
    }
    let to = walls.join(&name);
    fs::create_dir_all(&to).map_err(e)?;
    for f in found {
        fs::copy(&f, to.join(f.file_name().unwrap_or_default())).map_err(e)?;
    }
    // Refuse broken files now instead of showing nothing later.
    if let Err(why) = open(walls, &name, (640, 360), 1) {
        let _ = fs::remove_dir_all(&to);
        return Err(why);
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("meowpaper-lib-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("walls")).unwrap();
        d
    }
    fn png(p: &Path) {
        image::RgbaImage::new(4, 4).save(p).unwrap();
    }

    #[test]
    fn frame10_after_frame2() {
        let mut v = vec![PathBuf::from("f10.png"), PathBuf::from("f2.png"), PathBuf::from("f1.png")];
        v.sort_by_key(|p| natural(p));
        assert_eq!(v, [PathBuf::from("f1.png"), PathBuf::from("f2.png"), PathBuf::from("f10.png")]);
    }

    #[test]
    fn cannot_leave_the_folder() {
        let h = home("escape");
        let w = h.join("walls");
        png(&h.join("secret.png"));
        fs::create_dir_all(w.join("bad")).unwrap();
        for f in ["../../secret.png", "C:\\Windows\\x.png", "\\\\server\\share\\x.png", "/x.png", "a.png:b"] {
            fs::write(w.join("bad/wall.ini"), format!("type=image\nfile={f}")).unwrap();
            let err = open(&w, "bad", (40, 40), 1).err().unwrap();
            assert!(err.contains("outside"), "{f}: {err}");
        }
        for n in ["..", "../walls", "C:", "", "a/b"] {
            assert!(open(&w, n, (40, 40), 1).is_err(), "{n}");
        }
    }

    #[test]
    fn import_then_open() {
        let h = home("import");
        let w = h.join("walls");
        png(&h.join("cat.png"));
        assert_eq!(import(&w, &h.join("cat.png")).unwrap(), "cat");
        assert_eq!(import(&w, &h.join("cat.png")).unwrap(), "cat-2");
        fs::create_dir_all(h.join("run")).unwrap();
        png(&h.join("run/1.png"));
        png(&h.join("run/2.png"));
        assert_eq!(import(&w, &h.join("run")).unwrap(), "run");
        fs::write(h.join("x.exe"), b"MZ").unwrap();
        assert!(import(&w, &h.join("x.exe")).is_err());
        fs::write(h.join("broken.gif"), b"GIF89a oops").unwrap();
        assert!(import(&w, &h.join("broken.gif")).is_err() && !w.join("broken").exists());
        png(&w.join("loose.png"));
        assert_eq!(list(&w), ["cat", "cat-2", "loose.png", "run"]);
        for n in list(&w) {
            assert!(open(&w, &n, (40, 40), 1).is_ok(), "{n}");
        }
    }

    #[test]
    fn videos_in_every_place() {
        let h = home("video");
        let w = h.join("walls");
        // Characters that would mean something in a URL
        let clip = h.join("50% #1 貓.mp4");
        crate::video::tests::write_mp4(&clip, &[0xff0000; 3]);
        assert_eq!(import(&w, &clip).unwrap(), "50% #1 貓");
        fs::create_dir_all(w.join("mixed")).unwrap();
        fs::copy(&clip, w.join("mixed/clip.MP4")).unwrap();
        fs::copy(&clip, w.join("loose.mp4")).unwrap();
        png(&w.join("mixed/preview.png"));
        assert_eq!(list(&w), ["50% #1 貓", "loose.mp4", "mixed"]);
        for (ini, wide) in [("", 320), ("type=video", 320), ("file=clip.MP4", 320), ("type=image", 4)] {
            fs::write(w.join("mixed/wall.ini"), ini).unwrap();
            assert_eq!(open(&w, "mixed", (40, 40), 1).unwrap().size().0, wide, "{ini}");
        }
        assert_eq!(open(&w, "loose.mp4", (40, 40), 1).unwrap().size().0, 320);
        fs::write(h.join("broken.mp4"), b"nope").unwrap();
        assert!(import(&w, &h.join("broken.mp4")).is_err() && !w.join("broken").exists());
    }

    #[test]
    fn bundled_walls_open() {
        let w = Path::new(env!("CARGO_MANIFEST_DIR")).join("walls");
        assert!(list(&w).len() >= 2);
        for n in list(&w) {
            open(&w, &n, (1920, 1080), 1).unwrap_or_else(|e| panic!("{n}: {e}"));
        }
    }
}
