//! Optional embedded local cover art. Never fetches artwork or decodes media audio.
//! Header parsing is intentionally conservative and all native decoding is preflighted.
use std::{
    ffi::c_void,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, Prefix},
    ptr::null_mut,
};

use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

const HEADER_LIMIT: usize = 4 * 1024 * 1024;
const PICTURE_LIMIT: usize = 1024 * 1024;
const DIM_LIMIT: u32 = 1024;
const VIEW_LIMIT: u32 = 384;
const PIXEL_ARGB: i32 = 0x0026200a;

#[derive(Debug)]
pub struct Artwork {
    pub width: i32,
    pub height: i32,
    /// Opaque BGRA matted against black, top row first, stride = width * 4 bytes.
    pub pixels: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Png,
    Jpeg,
}

fn mime(s: &[u8]) -> Option<Kind> {
    if s.eq_ignore_ascii_case(b"image/png") {
        Some(Kind::Png)
    } else if s.eq_ignore_ascii_case(b"image/jpeg") || s.eq_ignore_ascii_case(b"image/jpg") {
        Some(Kind::Jpeg)
    } else {
        None
    }
}
fn valid_dims(w: u32, h: u32) -> Option<(u32, u32)> {
    (w > 0 && h > 0 && w <= DIM_LIMIT && h <= DIM_LIMIT).then_some((w, h))
}
fn be32(b: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
}
fn be16(b: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(..2)?.try_into().ok()?))
}
fn syncsafe(b: &[u8]) -> Option<usize> {
    let b = b.get(..4)?;
    if b.iter().any(|x| *x >= 128) {
        return None;
    }
    Some(b.iter().fold(0usize, |v, x| (v << 7) | *x as usize))
}
// PNG's CRC protects ordinary corrupted metadata/image chunks. Use a fixed
// table (no allocation); native decoding still validates the compressed image.
const fn png_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut j = 0;
        while j < 8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xedb88320
            } else {
                c >> 1
            };
            j += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}
const PNG_CRC: [u32; 256] = png_crc_table();
fn chunk_crc(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in data {
        c = (c >> 8) ^ PNG_CRC[((c ^ *b as u32) & 255) as usize];
    }
    !c
}

fn png_dims(b: &[u8]) -> Option<(u32, u32)> {
    // One IHDR, first chunk, exact length; valid lossless color type/bit depth
    // and method combinations. Compression/lossless decode is delegated to GDI+.
    if b.get(..8)? != b"\x89PNG\r\n\x1a\n" || be32(b.get(8..)?)? != 13 || b.get(12..16)? != b"IHDR"
    {
        return None;
    }
    let w = be32(b.get(16..)?)?;
    let h = be32(b.get(20..)?)?;
    let depth = *b.get(24)?;
    let color = *b.get(25)?;
    if !match color {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        2 | 4 | 6 => matches!(depth, 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        _ => false,
    } || *b.get(26)? != 0
        || *b.get(27)? != 0
        || *b.get(28)? > 1
        || b.len() < 33
    {
        return None;
    }
    let dims = valid_dims(w, h)?;
    let mut at = 8;
    let mut first = true;
    let mut has_data = false;
    // Validate chunk framing, one IHDR and terminal IEND before decode.
    while at < b.len() {
        let n = be32(b.get(at..)?)? as usize;
        let kind = b.get(at + 4..at + 8)?;
        let end = at.checked_add(12)?.checked_add(n)?;
        if end > b.len() {
            return None;
        }
        if chunk_crc(b.get(at + 4..end - 4)?) != be32(b.get(end - 4..end)?)? {
            return None;
        }
        if kind == b"IHDR" && !first {
            return None;
        }
        // No animated PNG or embedded compressed metadata.
        if matches!(
            kind,
            b"acTL" | b"fcTL" | b"fdAT" | b"iCCP" | b"zTXt" | b"iTXt" | b"eXIf"
        ) {
            return None;
        }
        if kind == b"IDAT" && n > 0 {
            has_data = true;
        }
        if kind == b"IEND" {
            return (n == 0 && has_data && end == b.len()).then_some(dims);
        }
        first = false;
        at = end;
    }
    None
}
fn jpeg_dims(b: &[u8]) -> Option<(u32, u32)> {
    if b.get(..2)? != b"\xff\xd8" || b.get(b.len().checked_sub(2)?..)? != b"\xff\xd9" {
        return None;
    }
    let mut at = 2usize;
    let mut dims = None;
    // Scan marker segments up to Start Of Scan. Baseline, extended sequential,
    // or progressive 8-bit JPEG only. Actual decode verifies the entropy stream.
    while at < b.len() {
        if *b.get(at)? != 0xff {
            return None;
        }
        while b.get(at) == Some(&0xff) {
            at += 1
        }
        let m = *b.get(at)?;
        at += 1;
        if matches!(m, 0x00 | 0xd8 | 0xd9 | 0x01 | 0xd0..=0xd7) {
            return None;
        }
        let n = be16(b.get(at..)?)? as usize;
        if n < 2 {
            return None;
        }
        let end = at.checked_add(n)?;
        let s = b.get(at + 2..end)?;
        if matches!(m,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) {
            if !matches!(m, 0xc0 | 0xc1 | 0xc2) || dims.is_some() || *s.first()? != 8 {
                return None;
            }
            let h = be16(s.get(1..)?)? as u32;
            let w = be16(s.get(3..)?)? as u32;
            let components = *s.get(5)? as usize;
            if !matches!(components, 1 | 3) || s.len() != 6 + 3 * components {
                return None;
            }
            dims = Some(valid_dims(w, h)?);
        }
        // DNL can redefine height after the initial frame.
        if m == 0xdc {
            return None;
        }
        if m == 0xda {
            let components = *s.first()? as usize;
            if !(1..=3).contains(&components) || s.len() != 4 + 2 * components || end + 2 >= b.len()
            {
                return None;
            }
            return dims;
        }
        at = end;
    }
    None
}
fn dimensions(kind: Kind, b: &[u8]) -> Option<(u32, u32)> {
    if b.is_empty() || b.len() > PICTURE_LIMIT {
        return None;
    }
    match kind {
        Kind::Png => png_dims(b),
        Kind::Jpeg => jpeg_dims(b),
    }
}
fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, tail) = b.split_at_checked(n)?;
    *b = tail;
    Some(a)
}
fn take_u32(b: &mut &[u8]) -> Option<u32> {
    be32(take(b, 4)?)
}
fn terminated<'a>(b: &mut &'a [u8], unit: usize) -> Option<&'a [u8]> {
    let n = match unit {
        1 => b.iter().position(|v| *v == 0)?,
        2 => b
            .chunks_exact(2)
            .position(|v| v == [0, 0])?
            .checked_mul(2)?,
        _ => return None,
    };
    let text = take(b, n)?;
    take(b, unit)?;
    Some(text)
}
struct Picture<'a> {
    kind: Kind,
    data: &'a [u8],
    front: bool,
}
fn apic(mut b: &[u8], major: u8) -> Option<Picture<'_>> {
    let enc = *take(&mut b, 1)?.first()?;
    if enc > 3 || (major == 3 && enc > 1) {
        return None;
    }
    let kind = mime(terminated(&mut b, 1)?)?;
    let code = *take(&mut b, 1)?.first()?;
    if code > 20 {
        return None;
    }
    // Encodings 1/2 use two-byte terminators aligned to the description.
    terminated(&mut b, if matches!(enc, 1 | 2) { 2 } else { 1 })?;
    dimensions(kind, b)?;
    Some(Picture {
        kind,
        data: b,
        front: code == 3,
    })
}
fn id3_picture(mut b: &[u8], major: u8) -> Option<Picture<'_>> {
    let mut fallback = None;
    while b.len() >= 10 && b.first() != Some(&0) {
        let header = take(&mut b, 10)?;
        if !header[..4]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return None;
        }
        let length = if major == 4 {
            syncsafe(&header[4..8])?
        } else {
            be32(&header[4..8])? as usize
        };
        if length == 0 {
            return None;
        }
        let frame = take(&mut b, length)?;
        // Status-only preservation/read-only flags do not change the body.
        let status_mask = if major == 3 { 0xe0 } else { 0x70 };
        if &header[..4] == b"APIC" && header[8] & !status_mask == 0 && header[9] == 0 {
            if let Some(p) = apic(frame, major) {
                if p.front {
                    return Some(p);
                }
                if fallback.is_none() {
                    fallback = Some(p)
                }
            }
        }
    }
    fallback
}
// Non-transforming ID3 extended headers are compatible with ordinary cover
// frames. Tag-wide unsynchronisation and transformed APIC payloads remain
// unsupported; no decompression/encryption/remote artwork is introduced.
fn id3_frame_bytes(data: &[u8], major: u8, extended: bool) -> Option<&[u8]> {
    if !extended {
        return Some(data);
    }
    if major == 3 {
        // v2.3 length excludes its own four bytes; flags/padding are mandatory
        // and the optional CRC is only present with the corresponding flag.
        let n = be32(data)? as usize;
        let ext = data.get(4..4usize.checked_add(n)?)?;
        let flags = be16(ext)?;
        if !matches!((n, flags), (6, 0) | (10, 0x8000)) {
            return None;
        }
        let padding = be32(ext.get(2..)?)? as usize;
        let rest = data.get(4 + n..)?;
        let frame_end = rest.len().checked_sub(padding)?;
        if rest[frame_end..].iter().any(|b| *b != 0) {
            return None;
        }
        let frames = &rest[..frame_end];
        if flags == 0x8000 && chunk_crc(frames) != be32(ext.get(6..)?)? {
            return None;
        }
        Some(frames)
    } else {
        // v2.4 extended length includes itself. Validate known flag lengths
        // and any supplied CRC before skipping the extended bytes.
        let n = syncsafe(data)?;
        let mut ext = data.get(4..n)?;
        if n < 6 || take(&mut ext, 1)? != [1] {
            return None;
        }
        let flags = *take(&mut ext, 1)?.first()?;
        if flags & !0x70 != 0 {
            return None;
        }
        let frames = data.get(n..)?;
        for (flag, expected) in [(0x40, 0usize), (0x20, 5), (0x10, 1)] {
            if flags & flag == 0 {
                continue;
            }
            if *take(&mut ext, 1)?.first()? as usize != expected {
                return None;
            }
            let bytes = take(&mut ext, expected)?;
            if flag == 0x20 {
                if bytes.iter().any(|x| *x >= 128) || bytes[0] > 15 {
                    return None;
                }
                let crc = bytes.iter().fold(0u64, |v, x| (v << 7) | *x as u64);
                if crc != chunk_crc(frames) as u64 {
                    return None;
                }
            }
        }
        if !ext.is_empty() {
            return None;
        }
        Some(frames)
    }
}
fn id3(file: &mut File) -> Option<Artwork> {
    let mut h = [0u8; 10];
    file.read_exact(&mut h).ok()?;
    if &h[..3] != b"ID3" || !matches!(h[3], 3 | 4) || h[4] != 0 {
        return None;
    }
    let major = h[3];
    let allowed = if major == 3 { 0x40 } else { 0x50 }; // extended header and v2.4 footer only
    if h[5] & !allowed != 0 {
        return None;
    }
    let footer = major == 4 && h[5] & 0x10 != 0;
    let len = syncsafe(&h[6..10])?;
    if len == 0 || len > HEADER_LIMIT - h.len() - if footer { 10 } else { 0 } {
        return None;
    }
    let mut data = vec![0; len];
    file.read_exact(&mut data).ok()?;
    if footer {
        let mut tail = [0u8; 10];
        file.read_exact(&mut tail).ok()?;
        if &tail[..3] != b"3DI" || tail[3..] != h[3..] {
            return None;
        }
    }
    let frames = id3_frame_bytes(&data, major, h[5] & 0x40 != 0)?;
    let p = id3_picture(frames, major)?;
    decode(p.kind, p.data)
}
fn flac_picture(mut b: &[u8]) -> Option<Picture<'_>> {
    let code = take_u32(&mut b)?;
    if code > 20 {
        return None;
    }
    let mime_len = take_u32(&mut b)? as usize;
    let kind = mime(take(&mut b, mime_len)?)?;
    let desc = take_u32(&mut b)? as usize;
    take(&mut b, desc)?;
    let w = take_u32(&mut b)?;
    let h = take_u32(&mut b)?;
    let _depth = take_u32(&mut b)?;
    let _colors = take_u32(&mut b)?;
    let data_len = take_u32(&mut b)? as usize;
    if data_len != b.len() {
        return None;
    }
    let (aw, ah) = dimensions(kind, b)?;
    if (w != 0 && w != aw) || (h != 0 && h != ah) {
        return None;
    }
    Some(Picture {
        kind,
        data: b,
        front: code == 3,
    })
}
fn flac(file: &mut File) -> Option<Artwork> {
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).ok()?;
    if &magic != b"fLaC" {
        return None;
    }
    let mut used = 4usize;
    let mut fallback: Option<(Kind, Vec<u8>)> = None;
    // Metadata only; count skipped bytes within the bounded header window.
    // Keep at most one encoded fallback; decode exactly one selected picture.
    for _ in 0..256 {
        let mut h = [0u8; 4];
        file.read_exact(&mut h).ok()?;
        let n = ((h[1] as usize) << 16) | ((h[2] as usize) << 8) | h[3] as usize;
        used = used.checked_add(4)?.checked_add(n)?;
        if used > HEADER_LIMIT {
            break;
        }
        if h[0] & 0x7f == 6 && n <= PICTURE_LIMIT + 4096 {
            let mut data = vec![0; n];
            file.read_exact(&mut data).ok()?;
            if let Some(p) = flac_picture(&data) {
                if p.front {
                    return decode(p.kind, p.data);
                } else if fallback.is_none() {
                    fallback = Some((p.kind, p.data.to_vec()))
                }
            }
        } else {
            file.seek(SeekFrom::Current(n as i64)).ok()?;
        }
        if h[0] & 0x80 != 0 {
            break;
        }
    }
    fallback.and_then(|(kind, data)| decode(kind, &data))
}

fn local_disk(path: &Path) -> bool {
    let drive = match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
            _ => return false,
        },
        _ => return false,
    };
    if !path.is_absolute() {
        return false;
    }
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}
fn artwork_ext(path: &Path) -> Option<bool> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("mp3") {
        Some(true)
    } else if ext.eq_ignore_ascii_case("flac") {
        Some(false)
    } else {
        None
    }
}
pub fn load(path: &Path) -> Option<Artwork> {
    // The main file picker already validates selection; repeat its ordinary
    // local-file checks when this delayed worker opens the selected path.
    let mp3 = artwork_ext(path)?;
    if !local_disk(path) {
        return None;
    }
    let actual = fs::canonicalize(path).ok()?;
    if !local_disk(&actual) || artwork_ext(&actual) != Some(mp3) || !actual.is_file() {
        return None;
    }
    let s = actual.to_str()?;
    let ordinary = s.strip_prefix(r"\\?\").unwrap_or(s);
    if ordinary.as_bytes().iter().skip(2).any(|b| *b == b':') {
        return None;
    }
    let mut file = File::open(&actual).ok()?;
    if mp3 {
        id3(&mut file)
    } else {
        flac(&mut file)
    }
}

// GDI+ flat API. The stream and original decoded image outlive rendering;
// the pixel vector outlives the output bitmap which borrows its buffer.
#[repr(C)]
struct StartupInput {
    version: u32,
    callback: *mut c_void,
    suppress_thread: i32,
    suppress_external: i32,
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const StartupInput, output: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipLoadImageFromStream(stream: *mut c_void, image: *mut *mut c_void) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipGetImageWidth(image: *mut c_void, w: *mut u32) -> i32;
    fn GdipGetImageHeight(image: *mut c_void, h: *mut u32) -> i32;
    fn GdipCreateBitmapFromScan0(
        w: i32,
        h: i32,
        stride: i32,
        format: i32,
        pixels: *mut u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    fn GdipGetImageGraphicsContext(image: *mut c_void, g: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(g: *mut c_void) -> i32;
    fn GdipSetInterpolationMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipSetCompositingMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipDrawImageRectI(
        g: *mut c_void,
        image: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> i32;
    fn GdipFlush(g: *mut c_void, intention: i32) -> i32;
}
#[link(name = "shlwapi")]
extern "system" {
    fn SHCreateMemStream(data: *const u8, len: u32) -> *mut c_void;
}
struct Startup(usize);
impl Drop for Startup {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}
struct Stream(*mut c_void);
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let vtable = *(self.0 as *mut *const *const c_void);
            let release: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtable.add(2));
            release(self.0);
        }
    }
}
struct Image(*mut c_void);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.0);
        }
    }
}
struct Graphics(*mut c_void);
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.0);
        }
    }
}

fn decode(kind: Kind, bytes: &[u8]) -> Option<Artwork> {
    let expected = dimensions(kind, bytes)?;
    // Scale down; never enlarge a small original picture.
    let denom = expected.0.max(expected.1);
    let scaled = denom.min(VIEW_LIMIT);
    let w = (expected.0 * scaled / denom).max(1) as i32;
    let h = (expected.1 * scaled / denom).max(1) as i32;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let input = StartupInput {
            version: 1,
            callback: null_mut(),
            suppress_thread: 0,
            suppress_external: 1,
        };
        let mut token = 0usize;
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            return None;
        }
        let _init = Startup(token);
        let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        if stream.is_null() {
            return None;
        }
        let stream = Stream(stream);
        let mut raw = null_mut();
        let status = GdipLoadImageFromStream(stream.0, &mut raw);
        if raw.is_null() {
            return None;
        }
        let src = Image(raw);
        if status != 0 {
            return None;
        }
        let mut aw = 0;
        let mut ah = 0;
        if GdipGetImageWidth(src.0, &mut aw) != 0
            || GdipGetImageHeight(src.0, &mut ah) != 0
            || (aw, ah) != expected
        {
            return None;
        }
        let mut output = null_mut();
        let status =
            GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_ARGB, pixels.as_mut_ptr(), &mut output);
        if output.is_null() {
            return None;
        }
        let dst = Image(output);
        if status != 0 {
            return None;
        }
        let mut g = null_mut();
        let status = GdipGetImageGraphicsContext(dst.0, &mut g);
        if g.is_null() {
            return None;
        }
        let graphics = Graphics(g);
        if status != 0
            || GdipSetInterpolationMode(graphics.0, 7) != 0
            || GdipSetCompositingMode(graphics.0, 1) != 0
            || GdipDrawImageRectI(graphics.0, src.0, 0, 0, w, h) != 0
            || GdipFlush(graphics.0, 1) != 0
        {
            return None;
        }
        drop(graphics);
        drop(dst);
        drop(src);
        drop(stream);
        drop(_init);
    }
    // Native StretchDIBits ignores alpha. Composite straight-alpha color onto
    // the black canvas in place, avoiding another image-sized allocation.
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3] as u16;
        for c in &mut px[..3] {
            *c = (((*c as u16) * a + 127) / 255) as u8;
        }
        px[3] = 255;
    }
    Some(Artwork {
        width: w,
        height: h,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, path::PathBuf};
    fn crc32(b: &[u8]) -> u32 {
        let mut c = !0u32;
        for x in b {
            c ^= *x as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    (c >> 1) ^ 0xedb88320
                } else {
                    c >> 1
                }
            }
        }
        !c
    }
    fn chunk(b: &mut Vec<u8>, name: &[u8; 4], d: &[u8]) {
        b.extend_from_slice(&(d.len() as u32).to_be_bytes());
        let start = b.len();
        b.extend_from_slice(name);
        b.extend_from_slice(d);
        b.extend_from_slice(&crc32(&b[start..]).to_be_bytes());
    }
    // Original two-color opaque geometric PNG, no external media or assets.
    fn synthetic_png(w: u32, h: u32) -> Vec<u8> {
        synthetic_png_with_alpha(w, h, [240, 20, 10, 255], [10, 40, 230, 255])
    }
    fn synthetic_png_with_alpha(w: u32, h: u32, top: [u8; 4], bottom: [u8; 4]) -> Vec<u8> {
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut p, b"IHDR", &ihdr);
        let mut raw = Vec::new();
        for y in 0..h {
            raw.push(0);
            for _ in 0..w {
                raw.extend_from_slice(if y < h / 2 { &top } else { &bottom })
            }
        }
        assert!(raw.len() < 65536);
        let len = raw.len() as u16;
        let mut z = vec![0x78, 0x01, 0x01];
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(&raw);
        let (mut a, mut b) = (1u32, 0u32);
        for x in &raw {
            a = (a + *x as u32) % 65521;
            b = (b + a) % 65521
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        chunk(&mut p, b"IDAT", &z);
        chunk(&mut p, b"IEND", &[]);
        p
    }
    fn ss(n: usize) -> [u8; 4] {
        [
            (n >> 21) as u8 & 127,
            (n >> 14) as u8 & 127,
            (n >> 7) as u8 & 127,
            n as u8 & 127,
        ]
    }
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    fn fixture(ext: &str, b: &[u8]) -> Fixture {
        static SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "prism-artwork-{}-{}-cover-fixture.{ext}",
            std::process::id(),
            SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.write_all(b).unwrap();
        drop(file);
        Fixture(path)
    }
    fn assert_image(a: Artwork) {
        assert_eq!((a.width, a.height), (32, 16));
        assert_eq!(a.pixels.len(), 32 * 16 * 4);
        let top = &a.pixels[(3 * 32 + 15) * 4..][..4];
        let bottom = &a.pixels[(12 * 32 + 15) * 4..][..4];
        assert!(
            top[2] > 200 && top[0] < 50 && top[3] > 200,
            "top row {top:?}"
        );
        assert!(
            bottom[0] > 200 && bottom[2] < 50 && bottom[3] > 200,
            "bottom row {bottom:?}"
        );
    }
    #[test]
    fn native_id3_apic_and_flac_picture() {
        let image = synthetic_png(32, 16);
        let mut apic = vec![0];
        apic.extend_from_slice(b"image/png\x00\x03\x00");
        apic.extend_from_slice(&image);
        let mut frame = b"APIC".to_vec();
        frame.extend_from_slice(&ss(apic.len()));
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(&apic);
        let mut tag = b"ID3\x04\x00\x00".to_vec();
        tag.extend_from_slice(&ss(frame.len()));
        tag.extend_from_slice(&frame);
        let mp3 = fixture("mp3", &tag);
        assert_image(load(&mp3.0).expect("native PNG APIC decode"));
        let mut picture = Vec::new();
        for n in [3u32, 9] {
            picture.extend_from_slice(&n.to_be_bytes())
        }
        picture.extend_from_slice(b"image/png");
        for n in [0u32, 32, 16, 32, 0, image.len() as u32] {
            picture.extend_from_slice(&n.to_be_bytes())
        }
        picture.extend_from_slice(&image);
        let size = picture.len();
        let mut flac = b"fLaC".to_vec();
        flac.extend_from_slice(&[0x86, (size >> 16) as u8, (size >> 8) as u8, size as u8]);
        flac.extend_from_slice(&picture);
        let flac = fixture("flac", &flac);
        assert_image(load(&flac.0).expect("native FLAC picture decode"));
    }
    #[test]
    fn ordinary_id3_extended_status_and_footer() {
        let image = synthetic_png(32, 16);
        let mut apic = vec![0];
        apic.extend_from_slice(b"image/png\x00\x03\x00");
        apic.extend_from_slice(&image);
        // ID3v2.3 extended header size excludes itself; read-only status flag
        // does not change APIC bytes.
        let mut frame = b"APIC".to_vec();
        frame.extend_from_slice(&(apic.len() as u32).to_be_bytes());
        frame.extend_from_slice(&[0x20, 0]);
        frame.extend_from_slice(&apic);
        let mut data = Vec::new();
        data.extend_from_slice(&6u32.to_be_bytes());
        data.extend_from_slice(&[0, 0]);
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&frame);
        let mut tag = b"ID3\x03\x00\x40".to_vec();
        tag.extend_from_slice(&ss(data.len()));
        tag.extend_from_slice(&data);
        let v3 = fixture("mp3", &tag);
        assert_image(load(&v3.0).expect("v2.3 status + extended header"));
        // ID3v2.4 extended size includes itself; footer is outside tag size.
        let mut frame = b"APIC".to_vec();
        frame.extend_from_slice(&ss(apic.len()));
        frame.extend_from_slice(&[0x10, 0]);
        frame.extend_from_slice(&apic);
        let mut body = ss(6).to_vec();
        body.extend_from_slice(&[1, 0]);
        body.extend_from_slice(&frame);
        let mut tag = b"ID3\x04\x00\x50".to_vec();
        tag.extend_from_slice(&ss(body.len()));
        tag.extend_from_slice(&body);
        let mut footer = b"3DI".to_vec();
        footer.extend_from_slice(&tag[3..10]);
        tag.extend_from_slice(&footer);
        let v4 = fixture("mp3", &tag);
        assert_image(load(&v4.0).expect("v2.4 extended header + footer"));
        // Ordinary truncated footer and impossible extended length hide cover.
        tag.pop();
        let short = fixture("mp3", &tag);
        assert!(load(&short.0).is_none());
        assert!(id3_frame_bytes(&[0, 0, 0, 99, 1, 0], 4, true).is_none());
        assert!(id3_frame_bytes(&[0, 0, 0, 6, 0, 0, 0, 0, 0, 10], 3, true).is_none());
    }
    #[test]
    fn corrupt_png_crc_and_local_path_rejected() {
        let mut p = synthetic_png(16, 16);
        p[32] ^= 1; // harmless IHDR CRC mismatch, no changed decoded dimensions
        assert!(png_dims(&p).is_none());
        let mut p = synthetic_png(16, 16);
        p[45] ^= 1;
        assert!(png_dims(&p).is_none());
        assert!(!local_disk(Path::new(r"\\example.invalid\media\cover.mp3")));
        assert!(load(Path::new("non-absolute.mp3")).is_none());
    }

    #[test]
    fn transparent_png_black_matte() {
        let p = synthetic_png_with_alpha(32, 16, [240, 20, 10, 128], [10, 40, 230, 0]);
        let art = decode(Kind::Png, &p).expect("transparent PNG");
        let top = &art.pixels[(3 * 32 + 15) * 4..][..4];
        let bottom = &art.pixels[(12 * 32 + 15) * 4..][..4];
        assert!(
            (top[2] as i32 - 120).abs() <= 3 && top[0] <= 7 && top[3] == 255,
            "top matte {top:?}"
        );
        assert_eq!(bottom, &[0, 0, 0, 255]);
    }
    #[test]
    fn strict_png_limits_and_framing() {
        let mut p = synthetic_png(16, 16);
        assert_eq!(png_dims(&p), Some((16, 16)));
        p[16..20].copy_from_slice(&1025u32.to_be_bytes());
        assert_eq!(png_dims(&p), None);
        let mut p = synthetic_png(16, 16);
        p.pop();
        assert_eq!(png_dims(&p), None);
        let mut p = synthetic_png(16, 16);
        p[25] = 9;
        assert_eq!(png_dims(&p), None);
        assert!(dimensions(Kind::Png, &vec![0; PICTURE_LIMIT + 1]).is_none());
    }
    #[test]
    fn malformed_metadata_limits() {
        assert_eq!(syncsafe(&[0, 0, 0, 128]), None);
        assert!(apic(b"\x00-->\x00\x03\x00https://example.invalid", 4).is_none());
        assert!(apic(b"\x00image/png\x00\x03unterminated", 4).is_none());
        assert!(id3_picture(b"APIC\x00\x00\x00\x08\x00\x00x", 3).is_none());
        assert!(flac_picture(b"\x00\x00\x00\x03\xff\xff\xff\xff").is_none());
    }

    #[repr(C)]
    struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }
    #[link(name = "gdiplus")]
    extern "system" {
        fn GdipSaveImageToStream(
            image: *mut c_void,
            stream: *mut c_void,
            clsid: *const Guid,
            params: *const c_void,
        ) -> i32;
    }
    #[test]
    fn native_jpeg_scaled() {
        // Opaque geometric blue/red image created from local in-memory pixels,
        // JPEG encoded by the installed OS encoder, not drawn from any music.
        let w = 512;
        let h = 256;
        let mut pixels = vec![0u8; w * h * 4];
        for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(if i / w < h / 2 {
                &[10, 20, 240, 255]
            } else {
                &[230, 40, 10, 255]
            });
        }
        let encoded = unsafe {
            let input = StartupInput {
                version: 1,
                callback: null_mut(),
                suppress_thread: 0,
                suppress_external: 1,
            };
            let mut token = 0;
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            let _init = Startup(token);
            let mut bitmap = null_mut();
            assert_eq!(
                GdipCreateBitmapFromScan0(
                    w as i32,
                    h as i32,
                    (w * 4) as i32,
                    PIXEL_ARGB,
                    pixels.as_mut_ptr(),
                    &mut bitmap
                ),
                0
            );
            assert!(!bitmap.is_null());
            let image = Image(bitmap);
            let s = SHCreateMemStream(std::ptr::null(), 0);
            assert!(!s.is_null());
            let stream = Stream(s);
            let jpeg = Guid {
                d1: 0x557cf401,
                d2: 0x1a04,
                d3: 0x11d3,
                d4: [0x9a, 0x73, 0x00, 0x00, 0xf8, 0x1e, 0xf3, 0x2e],
            };
            assert_eq!(
                GdipSaveImageToStream(image.0, stream.0, &jpeg, std::ptr::null()),
                0
            );
            let vtable = *(stream.0 as *mut *const *const c_void);
            let seek: extern "system" fn(*mut c_void, i64, u32, *mut u64) -> i32 =
                std::mem::transmute(*vtable.add(5));
            let read: extern "system" fn(*mut c_void, *mut u8, u32, *mut u32) -> i32 =
                std::mem::transmute(*vtable.add(3));
            let mut len = 0u64;
            assert!(seek(stream.0, 0, 2, &mut len) >= 0);
            assert!(len > 0 && len as usize <= PICTURE_LIMIT);
            assert!(seek(stream.0, 0, 0, null_mut()) >= 0);
            let mut data = vec![0u8; len as usize];
            let mut actual = 0;
            assert!(read(stream.0, data.as_mut_ptr(), len as u32, &mut actual) >= 0);
            assert_eq!(actual as u64, len);
            data
        };
        assert_eq!(jpeg_dims(&encoded), Some((512, 256)));
        let a = decode(Kind::Jpeg, &encoded).expect("native JPEG");
        assert_eq!((a.width, a.height), (384, 192));
        assert_eq!(a.pixels.len(), 384 * 192 * 4);
        let top = &a.pixels[(32 * 384 + 100) * 4..][..4];
        let bottom = &a.pixels[(150 * 384 + 100) * 4..][..4];
        assert!(
            top[2] > 180 && top[0] < 80 && top[3] > 200,
            "top row {top:?}"
        );
        assert!(
            bottom[0] > 180 && bottom[2] < 80 && bottom[3] > 200,
            "bottom row {bottom:?}"
        );
    }

    #[test]
    fn jpeg_header_validation() {
        // Header only fixture exercises the dimension parser, never passed to decoder.
        let mut p = vec![
            0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 16, 0, 32, 1, 1, 0x11, 0, 0xff, 0xda, 0, 8, 1, 1,
            0, 0, 63, 0, 0, 0xff, 0xd9,
        ];
        assert_eq!(jpeg_dims(&p), Some((32, 16)));
        p[9] = 5;
        assert_eq!(jpeg_dims(&p), None);
    }
}
