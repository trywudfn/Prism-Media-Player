//! Local file selection and bounded, data-only playlist import.
use crate::queue::MAX_QUEUE;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Read;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW};

const MAX_PATH_UNITS: usize = 32767;
const MAX_DIALOG_UNITS: usize = 262144;
const MAX_PLAYLIST_BYTES: usize = 256 * 1024;
const MAX_PLAYLIST_LINES: usize = 2048;
const MAX_TOTAL_PLAYLIST_LINES: usize = 8192;
const MAX_TOTAL_PLAYLIST_BYTES: usize = 2 * 1024 * 1024;
const MEDIA_EXT:&str="mp4 m4v mkv webm avi mov qt mpg mpeg m2v m1v ts m2ts mts vob ogv ogg ogx flv f4v wmv asf 3gp 3g2 rm rmvb divx dv nut mp3 mp2 mp1 aac m4a m4b wav wave flac opus oga wma aiff aif aifc caf au snd ac3 eac3 dts mka amr a52 ape alac tak tta mpc spx mod xm s3m it mtm stm 669 voc ra sid wv dsf dff mid midi kar adx adts ac4 bmp png jpeg jpg gif tiff tif webp tga pnm ppm pgm pbm ico";
// Separate picker categories without changing the existing validated media allowlist.
const VIDEO_EXT:&str="mp4 m4v mkv webm avi mov qt mpg mpeg m2v m1v ts m2ts mts vob ogv ogg ogx flv f4v wmv asf 3gp 3g2 rm rmvb divx dv nut";
const AUDIO_EXT:&str="mp3 mp2 mp1 aac m4a m4b wav wave flac opus oga ogg wma aiff aif aifc caf au snd ac3 eac3 dts mka amr a52 ape alac tak tta mpc spx mod xm s3m it mtm stm 669 voc ra sid wv dsf dff mid midi kar adx adts ac4";
const IMAGE_EXT: &str = "bmp png jpeg jpg gif tiff tif webp tga pnm ppm pgm pbm ico";
fn patterns(exts: &str) -> String {
    exts.split_ascii_whitespace()
        .map(|e| format!("*.{e}"))
        .collect::<Vec<_>>()
        .join(";")
}
pub fn is_audio(p: &Path) -> bool {
    let e = ext(p);
    AUDIO_EXT.split_ascii_whitespace().any(|x| x == e)
}
fn media_filter() -> String {
    format!("All supported media\0{};*.m3u;*.m3u8\0Audio and music\0{}\0Video\0{}\0Images\0{}\0Local playlists\0*.m3u;*.m3u8\0All files\0*.*\0\0",patterns(MEDIA_EXT),patterns(AUDIO_EXT),patterns(VIDEO_EXT),patterns(IMAGE_EXT))
}
const SUB_EXT: &str = "srt ass ssa vtt sub idx smi sami scc ttml dfxp lrc";
fn ext(p: &Path) -> String {
    p.extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn is_media(p: &Path) -> bool {
    let e = ext(p);
    MEDIA_EXT.split_ascii_whitespace().any(|x| x == e)
}
fn is_playlist(p: &Path) -> bool {
    matches!(ext(p).as_str(), "m3u" | "m3u8")
}
fn is_subtitle(p: &Path) -> bool {
    let e = ext(p);
    SUB_EXT.split_ascii_whitespace().any(|x| x == e)
}

// Normalize ordinary local paths before any filesystem access. Relative
// playlist entries may contain '..' after joining their local parent.
fn normalize_drive_path(p: &Path) -> Option<PathBuf> {
    if p.as_os_str().encode_wide().count() > MAX_PATH_UNITS {
        return None;
    }
    let mut comp = p.components();
    let prefix = match comp.next()? {
        Component::Prefix(pr) => pr,
        _ => return None,
    };
    let (drive, verbatim) = match prefix.kind() {
        Prefix::Disk(d) => (d, false),
        Prefix::VerbatimDisk(d) => (d, true),
        _ => return None,
    };
    let root_component = comp.next()?;
    if !matches!(root_component, Component::RootDir) {
        return None;
    }
    let mut result = PathBuf::from(prefix.as_os_str());
    result.push(root_component.as_os_str());
    let mut depth = 0usize;
    for c in comp {
        match c {
            Component::Normal(name) => {
                let s = name.to_str()?;
                if s.is_empty()
                    || s.chars().any(|c| {
                        c.is_control()
                            || matches!(c, ':' | '<' | '>' | '|' | '?' | '*' | '"' | '/' | '\\')
                    })
                {
                    return None;
                }
                let base = s
                    .split('.')
                    .next()?
                    .trim_end_matches(' ')
                    .to_ascii_uppercase();
                if matches!(
                    base.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                ) || ["COM", "LPT"].iter().any(|prefix| {
                    base.strip_prefix(prefix).is_some_and(|suffix| {
                        matches!(
                            suffix,
                            "0" | "1"
                                | "2"
                                | "3"
                                | "4"
                                | "5"
                                | "6"
                                | "7"
                                | "8"
                                | "9"
                                | "\u{b9}"
                                | "\u{b2}"
                                | "\u{b3}"
                        )
                    })
                }) {
                    return None;
                }
                result.push(name);
                depth += 1;
            }
            Component::ParentDir if !verbatim && depth > 0 => {
                result.pop();
                depth -= 1;
            }
            Component::CurDir if !verbatim => {}
            _ => return None,
        }
    }
    let root = [drive as u16, ':' as u16, '\\' as u16, 0];
    // Removable, fixed, CD-ROM, RAM disk; not mapped network or unknown.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6) {
        return None;
    }
    Some(result)
}
#[cfg(test)]
fn valid_drive_path(p: &Path) -> bool {
    normalize_drive_path(p).is_some()
}

// Reject redirected components before canonicalization so importing a local
// playlist cannot implicitly follow a junction/symlink into another location.
// This is a local-file policy check, not a race-proof filesystem sandbox.
fn check_regular_path(path: &Path) -> Result<(), String> {
    let mut comp = path.components();
    let prefix = comp.next().ok_or("Invalid local file path.")?;
    let root = comp.next().ok_or("Invalid local file path.")?;
    let mut current = PathBuf::from(prefix.as_os_str());
    current.push(root.as_os_str());
    let mut remaining = comp.peekable();
    if remaining.peek().is_none() {
        return Err("Choose a regular file, not a folder.".into());
    }
    while let Some(c) = remaining.next() {
        current.push(c.as_os_str());
        let meta = fs::symlink_metadata(&current).map_err(|_| "File not found or inaccessible.")?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("Choose a regular local file, not a redirected path.".into());
        }
        if remaining.peek().is_some() && !meta.is_dir()
            || remaining.peek().is_none() && !meta.is_file()
        {
            return Err("Choose a regular file, not a folder.".into());
        }
    }
    Ok(())
}
fn local_file(path: &Path) -> Result<PathBuf, String> {
    let path =
        normalize_drive_path(path).ok_or("Only normal files on local drives are supported.")?;
    check_regular_path(&path)?;
    let canonical =
        fs::canonicalize(&path).map_err(|_| "File not found or inaccessible.".to_owned())?;
    if normalize_drive_path(&canonical).is_none() {
        return Err("Network or device files are not supported.".into());
    }
    check_regular_path(&canonical)?;
    // Preserve the verbatim prefix for paths that exceed traditional Windows limits.
    let s = canonical.to_str().ok_or("Unsupported filename.")?;
    if let Some(ordinary) = s.strip_prefix(r"\\?\") {
        if ordinary.encode_utf16().count() < 260
            && !ordinary.split(['\\', '/']).any(|c| c.ends_with(['.', ' ']))
        {
            return Ok(PathBuf::from(ordinary));
        }
    }
    Ok(canonical)
}
struct PlaylistBudget {
    bytes_left: usize,
    lines_left: usize,
}
impl Default for PlaylistBudget {
    fn default() -> Self {
        Self {
            bytes_left: MAX_TOTAL_PLAYLIST_BYTES,
            lines_left: MAX_TOTAL_PLAYLIST_LINES,
        }
    }
}
fn parse_playlist(
    path: &Path,
    budget: &mut PlaylistBudget,
    limit: usize,
) -> Result<Vec<PathBuf>, String> {
    let max = MAX_PLAYLIST_BYTES.min(budget.bytes_left);
    if max == 0 || budget.lines_left == 0 || limit == 0 {
        return Err("Playlist import scan limit reached.".into());
    }
    let mut bytes = Vec::new();
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "Could not open playlist.")?;
    let metadata = file.metadata().map_err(|_| "Could not inspect playlist.")?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("Choose a regular local playlist file.".into());
    }
    file.take((max + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read playlist.")?;
    budget.bytes_left = budget.bytes_left.saturating_sub(bytes.len());
    if bytes.len() > max {
        return Err(if max == MAX_PLAYLIST_BYTES {
            "Playlist is larger than 256 KiB."
        } else {
            "Playlist import scan limit reached."
        }
        .into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "Playlist must be UTF-8 (M3U/M3U8).")?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let parent = path.parent().ok_or("Playlist has no parent directory.")?;
    let mut accepted = Vec::new();
    let max_lines = MAX_PLAYLIST_LINES.min(budget.lines_left);
    for line in text.lines().take(max_lines) {
        budget.lines_left -= 1;
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') || s.contains("://") || s.contains('\0') {
            continue;
        }
        let s = s
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(s);
        let item = Path::new(s);
        let candidate = if item.is_absolute() {
            item.to_path_buf()
        } else {
            if item.has_root() || matches!(item.components().next(), Some(Component::Prefix(_))) {
                continue;
            }
            parent.join(item)
        };
        if !is_media(&candidate) {
            continue;
        }
        if let Ok(p) = local_file(&candidate) {
            if is_media(&p) {
                accepted.push(p);
            }
        }
        if accepted.len() >= limit {
            break;
        }
    }
    if accepted.is_empty() {
        if budget.lines_left == 0 {
            Err("Playlist import scan limit reached.".into())
        } else {
            Err("Playlist has no supported local media files.".into())
        }
    } else {
        Ok(accepted)
    }
}
pub fn expand_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    let mut result = Vec::new();
    let mut budget = PlaylistBudget::default();
    let mut error = "No supported local media files selected.".to_owned();
    for path in paths.into_iter().take(MAX_QUEUE) {
        if result.len() >= MAX_QUEUE {
            break;
        }
        if !is_media(&path) && !is_playlist(&path) {
            error = "Selected file type is not supported.".into();
            continue;
        }
        let p = match local_file(&path) {
            Ok(p) => p,
            Err(e) => {
                error = e;
                continue;
            }
        };
        if is_media(&p) {
            result.push(p)
        } else if is_playlist(&p) {
            match parse_playlist(&p, &mut budget, MAX_QUEUE - result.len()) {
                Ok(items) => result.extend(items.into_iter().take(MAX_QUEUE - result.len())),
                Err(e) => error = e,
            }
        }
    }
    if result.is_empty() {
        Err(error)
    } else {
        Ok(result)
    }
}
fn parse_dialog(buf: &[u16], multiple: bool, file_offset: usize) -> Result<Vec<PathBuf>, String> {
    let first_end = buf
        .iter()
        .position(|&x| x == 0)
        .ok_or("Invalid file selection.")?;
    if first_end == 0 || first_end > MAX_PATH_UNITS {
        return Err("Invalid file selection.".into());
    }
    let first = PathBuf::from(OsString::from_wide(&buf[..first_end]));
    // OPENFILENAMEW.nFileOffset disambiguates a single NUL-terminated full
    // path from a directory followed by NUL-separated filenames.
    if file_offset > 0 && file_offset < first_end && matches!(buf[file_offset - 1], 0x005c | 0x002f)
    {
        return Ok(vec![first]);
    }
    if !multiple || file_offset != first_end + 1 {
        return Err("Invalid file selection.".into());
    }
    let names = buf.get(file_offset..).ok_or("Invalid file selection.")?;
    let end = names
        .windows(2)
        .position(|w| w == [0, 0])
        .ok_or("Invalid file selection.")?;
    if end == 0 {
        return Err("Invalid file selection.".into());
    }
    let mut paths = Vec::new();
    for part in names[..end].split(|x| *x == 0).take(MAX_QUEUE) {
        let name = PathBuf::from(OsString::from_wide(part));
        if name.components().count() != 1
            || !matches!(name.components().next(), Some(Component::Normal(_)))
        {
            return Err("Invalid filename in selection.".into());
        }
        paths.push(first.join(name));
    }
    Ok(paths)
}
fn picker(hwnd: HWND, filter: &str, title: &str, multiple: bool) -> Result<Vec<PathBuf>, String> {
    let mut buf = vec![0u16; MAX_DIALOG_UNITS];
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = hwnd;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER
        | OFN_FILEMUSTEXIST
        | OFN_PATHMUSTEXIST
        | OFN_NOCHANGEDIR
        | OFN_HIDEREADONLY
        | OFN_DONTADDTORECENT
        | OFN_NONETWORKBUTTON
        | OFN_NODEREFERENCELINKS;
    if multiple {
        ofn.Flags |= OFN_ALLOWMULTISELECT;
    }
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        let err = unsafe { CommDlgExtendedError() };
        return if err == 0 {
            Ok(vec![])
        } else if err == FNERR_BUFFERTOOSMALL {
            Err("Too many files selected at once.".into())
        } else {
            Err(format!("Windows file picker failed ({err})."))
        };
    }
    parse_dialog(&buf, multiple, ofn.nFileOffset as usize)
}
pub fn pick_media(hwnd: HWND) -> Result<Vec<PathBuf>, String> {
    let filter = media_filter();
    expand_paths(picker(hwnd, &filter, "Open media", true)?)
}
pub fn pick_subtitle(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    let patterns = SUB_EXT
        .split_ascii_whitespace()
        .map(|e| format!("*.{e}"))
        .collect::<Vec<_>>()
        .join(";");
    let filter = format!("Subtitle files\0{patterns}\0All files\0*.*\0\0");
    match picker(hwnd, &filter, "Add subtitles", false)?
        .into_iter()
        .next()
    {
        None => Ok(None),
        Some(p) => {
            let path = local_file(&p)?;
            if is_subtitle(&path) {
                Ok(Some(path))
            } else {
                Err("Unsupported subtitle file type.".into())
            }
        }
    }
}
struct DropHandle(isize);
impl Drop for DropHandle {
    fn drop(&mut self) {
        unsafe { DragFinish(self.0) }
    }
}
pub fn drop_paths(hdrop: isize) -> Vec<PathBuf> {
    if hdrop == 0 {
        return vec![];
    }
    let _finish = DropHandle(hdrop);
    let count =
        unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) }.min(MAX_QUEUE as u32);
    let mut paths = Vec::new();
    for i in 0..count {
        let len = unsafe { DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) } as usize;
        if len == 0 || len > MAX_PATH_UNITS {
            continue;
        }
        let mut b = vec![0u16; len + 1];
        let got = unsafe { DragQueryFileW(hdrop, i, b.as_mut_ptr(), b.len() as u32) } as usize;
        if got == len {
            paths.push(PathBuf::from(OsString::from_wide(&b[..got])))
        }
    }
    paths
}
#[cfg(test)]
mod tests {
    #[test]
    fn categorized_picker_lists_all_valid_media() {
        let filter = media_filter();
        assert!(filter.ends_with("\0\0"));
        assert!(filter.contains("Audio and music\0"));
        assert!(is_audio(Path::new("track.MP3")));
        assert!(is_audio(Path::new("song.flac")));
        assert!(!is_audio(Path::new("clip.mp4")));
        for e in MEDIA_EXT.split_ascii_whitespace() {
            assert!(
                VIDEO_EXT
                    .split_ascii_whitespace()
                    .chain(AUDIO_EXT.split_ascii_whitespace())
                    .chain(IMAGE_EXT.split_ascii_whitespace())
                    .any(|x| x == e),
                "missing category: {e}"
            );
        }
        for e in VIDEO_EXT
            .split_ascii_whitespace()
            .chain(AUDIO_EXT.split_ascii_whitespace())
            .chain(IMAGE_EXT.split_ascii_whitespace())
        {
            assert!(
                MEDIA_EXT.split_ascii_whitespace().any(|x| x == e),
                "unexpected category: {e}"
            );
        }
    }
    use super::*;
    fn buf(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn dialog_unicode_single_and_multi() {
        let p = parse_dialog(&buf("C:\\test\\日本語.mp4\0\0"), true, 8).unwrap();
        assert_eq!(p, [PathBuf::from("C:\\test\\日本語.mp4")]);
        let p = parse_dialog(&buf("C:\\test\0a.mp4\0b b.mkv\0\0"), true, 8).unwrap();
        assert_eq!(
            p,
            [
                PathBuf::from("C:\\test\\a.mp4"),
                PathBuf::from("C:\\test\\b b.mkv")
            ]
        );
        assert!(parse_dialog(&buf("C:\\test\0..\\evil.mp4\0\0"), true, 8).is_err());
        assert!(parse_dialog(&buf("C:\\test\0a.mp4\0\0"), false, 8).is_err());
        assert!(parse_dialog(&buf("C:\\bad"), true, 3).is_err());
    }
    #[test]
    fn dialog_single_ignores_stale_tail_and_multiselect_requires_terminator() {
        let first = PathBuf::from(r"C:\test\one.mp4");
        assert_eq!(
            parse_dialog(&buf("C:\\test\\one.mp4\0stale.mp4\0\0"), true, 8).unwrap(),
            [first.clone()]
        );
        assert_eq!(
            parse_dialog(&buf("C:\\test\\one.mp4\0"), false, 8).unwrap(),
            [first]
        );
        assert!(parse_dialog(&buf("C:\\test\0a.mp4\0b.mkv\0"), true, 8).is_err());
        assert!(parse_dialog(&buf("C:\\test\\one.mp4\0"), true, 0).is_err());
        assert!(parse_dialog(&buf("C:\\test\\one.mp4\0"), true, 9).is_err());
    }
    #[test]
    fn playlist_parent_path_and_aggregate_budget() {
        let root =
            std::env::temp_dir().join(format!("prism-playlist-budget-{}", std::process::id()));
        fs::create_dir(&root).expect("fresh synthetic fixture");
        let nested = root.join("lists");
        fs::create_dir(&nested).unwrap();
        let media = root.join("local.wav");
        fs::write(&media, b"synthetic path fixture").unwrap();
        let list = nested.join("valid.m3u");
        fs::write(&list, b"#EXTM3U\n../local.wav\n../local.wav\n").unwrap();
        let normalized = expand_paths(vec![list.clone()]).unwrap();
        assert_eq!(normalized.len(), 2);
        let expected = local_file(&media).unwrap();
        assert_eq!(normalized[0], expected);
        assert_eq!(normalized[1], expected);
        let mut budget = PlaylistBudget {
            bytes_left: 512,
            lines_left: 3,
        };
        let one = parse_playlist(&list, &mut budget, 1).unwrap();
        assert_eq!(one, [expected]);
        assert_eq!(budget.lines_left, 1);
        assert!(parse_playlist(&list, &mut budget, 1).is_err());
        assert_eq!(budget.lines_left, 0);
        let mut budget = PlaylistBudget {
            bytes_left: 2,
            lines_left: 100,
        };
        assert!(parse_playlist(&list, &mut budget, 100).is_err());
        assert_eq!(budget.bytes_left, 0);
        fs::remove_file(list).unwrap();
        fs::remove_file(media).unwrap();
        fs::remove_dir(nested).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn unsupported_and_remote() {
        assert!(!valid_drive_path(Path::new(r"\\server\share\a.mp4")));
        assert!(!valid_drive_path(Path::new(r"\\?\UNC\server\share\a.mp4")));
        assert!(!valid_drive_path(Path::new(r"C:\a.mp4:stream")));
        assert!(!valid_drive_path(Path::new(r"C:relative.mp4")));
        assert!(!valid_drive_path(Path::new(r"\\.\NUL")));
        assert!(expand_paths(vec![PathBuf::from("https://example.test/a.mp4")]).is_err());
        assert!(expand_paths(vec![PathBuf::from("run.exe")]).is_err());
    }
    #[test]
    fn playlist_local_data_only() {
        let root = std::env::temp_dir().join(format!("prism-playlist-test-{}", std::process::id()));
        fs::create_dir(&root).expect("fresh synthetic fixture");
        let p = root.join("local file.wav");
        fs::write(&p, b"test metadata only").unwrap();
        let other = root.join("other.mp4");
        fs::write(&other, b"test metadata only").unwrap();
        let list = root.join("list.m3u8");
        fs::write(&list,"\u{feff}#EXTM3U\n#EXTINF:1,Title\nlocal file.wav\nhttps://example.test/a.mp4\nmissing.mp3\nnested.m3u\n\"other.mp4\"\n").unwrap();
        let result = expand_paths(vec![list.clone()]).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].file_name().unwrap(), "local file.wav");
        assert_eq!(result[1].file_name().unwrap(), "other.mp4");
        fs::write(&list, vec![b'a'; MAX_PLAYLIST_BYTES + 1]).unwrap();
        assert!(expand_paths(vec![list.clone()]).is_err());
        for file in [p, other, list] {
            fs::remove_file(file).unwrap()
        }
        fs::remove_dir(&root).unwrap();
    }
}
