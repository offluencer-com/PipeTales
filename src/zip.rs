//! Reading and writing .zip files: just enough for a book (export and
//! import of a project, later Word and EPUB). Files are compressed with
//! deflate, or stored as they are when that is not smaller (pictures).
//! UTF-8 names, no zip64 (a zip stays under 4 GB).

use std::io::{self, Write};

/// One file (or folder, when the name ends with `/`) for a new zip.
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    /// Modified time, seconds since 1970 (local time is written).
    pub time: i64,
}

/// Files that are already packed: compressing them again only costs time.
fn already_packed(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    matches!(ext, "jpg" | "jpeg" | "png" | "webp" | "gif" | "zip" | "pdf" | "docx" | "epub" | "gz" | "7z" | "mp3" | "mp4" | "ogg")
}

/// Writes a zip one file at a time, so a big book never has to be in
/// memory at once.
pub struct Writer<W: Write> {
    out: W,
    central: Vec<u8>,
    offset: u64,
    count: usize,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Self {
        Writer { out, central: Vec::new(), offset: 0, count: 0 }
    }

    pub fn add(&mut self, e: &Entry) -> io::Result<()> {
        let crc = crc32fast::hash(&e.data);
        let packed = if already_packed(&e.name) || e.data.is_empty() {
            None
        } else {
            Some(miniz_oxide::deflate::compress_to_vec(&e.data, 6)).filter(|p| p.len() < e.data.len())
        };
        let (method, body): (u16, &[u8]) = match &packed {
            Some(p) => (8, p),
            None => (0, &e.data),
        };
        let (time, date) = dos_time(e.time);
        let name = e.name.as_bytes();
        if self.offset + (body.len() + 30 + name.len()) as u64 > u32::MAX as u64 || self.count >= u16::MAX as usize {
            return Err(io::Error::other("the book is too big for a zip file (over 4 GB or 65 535 files)"));
        }
        let mut head = Vec::with_capacity(30 + name.len());
        head.extend(0x04034b50u32.to_le_bytes());
        head.extend(20u16.to_le_bytes()); // version needed
        head.extend(0x0800u16.to_le_bytes()); // names are UTF-8
        head.extend(method.to_le_bytes());
        head.extend(time.to_le_bytes());
        head.extend(date.to_le_bytes());
        head.extend(crc.to_le_bytes());
        head.extend((body.len() as u32).to_le_bytes());
        head.extend((e.data.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes());
        head.extend(name);
        self.out.write_all(&head)?;
        self.out.write_all(body)?;

        let c = &mut self.central;
        c.extend(0x02014b50u32.to_le_bytes());
        c.extend(20u16.to_le_bytes()); // made by
        c.extend(head[4..30].iter()); // the same fields as above
        c.extend(0u16.to_le_bytes()); // comment
        c.extend(0u16.to_le_bytes()); // disk
        c.extend(0u16.to_le_bytes()); // internal attributes
        let folder = e.name.ends_with('/');
        c.extend((if folder { 0x10u32 } else { 0 }).to_le_bytes());
        c.extend((self.offset as u32).to_le_bytes());
        c.extend(name);
        self.offset += (head.len() + body.len()) as u64;
        self.count += 1;
        Ok(())
    }

    /// Writes the table of contents at the end; gives the output back.
    pub fn finish(mut self) -> io::Result<W> {
        let count = self.count as u16;
        self.out.write_all(&self.central)?;
        let mut end = Vec::with_capacity(22);
        end.extend(0x06054b50u32.to_le_bytes());
        end.extend([0u8; 4]); // disks
        end.extend(count.to_le_bytes());
        end.extend(count.to_le_bytes());
        end.extend((self.central.len() as u32).to_le_bytes());
        end.extend((self.offset as u32).to_le_bytes());
        end.extend(0u16.to_le_bytes());
        self.out.write_all(&end)?;
        Ok(self.out)
    }
}

/// Writes a zip with these entries.
#[cfg(test)]
pub fn write(out: &mut impl Write, entries: &[Entry]) -> io::Result<()> {
    let mut w = Writer::new(out);
    for e in entries {
        w.add(e)?;
    }
    w.finish().map(|_| ())
}

/// The files of a zip, unpacked: (name, data). Folders end with `/` and
/// have no data. Only names are checked here; see `safe_path` before
/// writing anything to disk.
pub fn read(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = || "this is not a zip file, or it is damaged".to_string();
    let u16_at = |i: usize| zip.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(bad);
    let u32_at = |i: usize| zip.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(bad);
    // the end record is in the last 64 KB (after it only a comment)
    let from = zip.len().saturating_sub(22 + 65535);
    let end = (from..zip.len().saturating_sub(21)).rev().find(|&i| zip[i..i + 4] == 0x06054b50u32.to_le_bytes()).ok_or_else(bad)?;
    let count = u16_at(end + 10)?;
    let mut at = u32_at(end + 16)?;
    let mut out = Vec::with_capacity(count);
    let mut total = 0usize;
    for _ in 0..count {
        if u32_at(at)? != 0x02014b50 {
            return Err(bad());
        }
        let method = u16_at(at + 10)?;
        let crc = u32_at(at + 16)? as u32;
        let packed_len = u32_at(at + 20)?;
        let size = u32_at(at + 24)?;
        let name_len = u16_at(at + 28)?;
        let skip = name_len + u16_at(at + 30)? + u16_at(at + 32)?;
        let local = u32_at(at + 42)?;
        let name = String::from_utf8_lossy(zip.get(at + 46..at + 46 + name_len).ok_or_else(bad)?).replace('\\', "/");
        at += 46 + skip;
        total += size;
        if total > 2_000_000_000 {
            return Err("this zip unpacks to more than 2 GB: that is not a book".into());
        }
        let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let body = zip.get(start..start + packed_len).ok_or_else(bad)?;
        let data = match method {
            0 => body.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(body, size).map_err(|_| bad())?,
            _ => return Err(format!("“{name}” is packed in a way PipeTales cannot read; zip the folder again")),
        };
        if data.len() != size || crc32fast::hash(&data) != crc {
            return Err(format!("“{name}” is damaged in the zip"));
        }
        out.push((name, data));
    }
    Ok(out)
}

/// A name from a zip as a safe relative path: never `..`, never from the
/// root, never a drive (`C:`), so unpacking cannot write outside its folder.
pub fn safe_path(name: &str) -> Option<std::path::PathBuf> {
    let mut path = std::path::PathBuf::new();
    for part in name.split('/') {
        match part {
            "" | "." => continue,
            ".." => return None,
            p if p.contains(':') || p.contains('\\') => return None,
            p => path.push(p),
        }
    }
    if name.starts_with('/') || path.as_os_str().is_empty() {
        return None;
    }
    Some(path)
}

/// Date and time the way zip keeps them (2-second steps, local time).
fn dos_time(secs: i64) -> (u16, u16) {
    use chrono::{Datelike, TimeZone, Timelike};
    let Some(t) = chrono::Local.timestamp_opt(secs, 0).single() else { return (0, 0x21) };
    let year = (t.year() - 1980).clamp(0, 127) as u16;
    let time = (t.hour() as u16) << 11 | (t.minute() as u16) << 5 | (t.second() as u16 / 2);
    let date = year << 9 | (t.month() as u16) << 5 | t.day() as u16;
    (time, date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_then_read_back() {
        let text = "Kao krivac pred sudom… ".repeat(200).into_bytes();
        let random: Vec<u8> = (0..5000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let entries = vec![
            Entry { name: "Metanoja/".into(), data: Vec::new(), time: 1_700_000_000 },
            Entry { name: "Metanoja/chapters/Prolog/Prolog.txt".into(), data: text.clone(), time: 1_700_000_000 },
            Entry { name: "Metanoja/images/slika.jpg".into(), data: random.clone(), time: 1_700_000_000 },
            Entry { name: "Metanoja/likovi/Đorđe Šćekić.txt".into(), data: b"".to_vec(), time: 0 },
        ];
        let mut zip = Vec::new();
        write(&mut zip, &entries).unwrap();
        assert!(zip.len() < text.len() / 4 + random.len() + 600, "text is compressed");
        // a picture is stored as it is (packing it again would be slow and gain nothing)
        let pic = zip.windows(random.len()).any(|w| w == random.as_slice());
        assert!(pic, "the .jpg is stored unpacked");
        let back = read(&zip).unwrap();
        assert_eq!(back.len(), 4);
        for (e, (name, data)) in entries.iter().zip(&back) {
            assert_eq!((&e.name, &e.data), (name, data));
        }
        // a damaged zip is an error, never a panic
        assert!(read(&zip[..zip.len() / 2]).is_err());
        assert!(read(b"not a zip").is_err());
        // a changed byte inside the packed text is noticed (checksum)
        let mut broken = zip.clone();
        broken[39 + 30 + 35 + 5] ^= 0xff;
        assert!(read(&broken).is_err());
    }

    #[test]
    fn names_that_would_leave_the_folder_are_refused() {
        assert_eq!(safe_path("Metanoja/chapters/a.txt"), Some("Metanoja/chapters/a.txt".into()));
        assert_eq!(safe_path("./a//b.txt"), Some("a/b.txt".into()));
        for bad in ["../evil.txt", "a/../../evil", "/etc/passwd", "C:/Windows/x", "a\\..\\b", "", "./"] {
            assert_eq!(safe_path(bad), None, "{bad}");
        }
    }
}
