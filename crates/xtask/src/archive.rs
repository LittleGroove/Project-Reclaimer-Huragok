//! The archives, made the same way on every computer: Linux's `.tar.gz` (plain ustar, the program's run bit in its
//! header, owned by nobody in particular) and the Mac's `.zip` (Unix modes, so the app's program stays runnable when
//! Finder or `ditto` unpacks it; deflated, never zip64, as the updater reads). Times come from one stamp
//! (`SOURCE_DATE_EPOCH`), so the same program packs to the same bytes.

use std::io::{Cursor, Write};

/// One file or folder in a zip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its path inside, with `/` (a folder's ending with one).
    pub name: String,
    /// Its bytes; `None` for a folder.
    pub data: Option<Vec<u8>>,
    /// Its Unix permissions (`0o755`, `0o644`).
    pub mode: u32,
}

/// A `.tar.gz` holding one file, `name`, with `mode`.
pub fn tar_gz(name: &str, data: &[u8], mode: u32, time: i64) -> std::io::Result<Vec<u8>> {
    // gzip's own time left at none: the tar header has the file's
    let gz = flate2::GzBuilder::new().write(Vec::new(), flate2::Compression::best());
    let mut tar = tar::Builder::new(gz);
    let mut header = tar::Header::new_ustar();
    header.set_path(name)?;
    header.set_size(data.len() as u64);
    header.set_mode(mode);
    header.set_mtime(u64::try_from(time).unwrap_or(0));
    header.set_uid(0);
    header.set_gid(0);
    header.set_entry_type(tar::EntryType::Regular);
    header.set_cksum();
    tar.append(&header, data)?;
    tar.into_inner()?.finish()
}

/// A `.zip` of `entries`, in their order.
pub fn zip(entries: &[Entry], time: i64) -> Result<Vec<u8>, String> {
    let failed = |error: zip::result::ZipError| format!("couldn't write the zip: {error}");
    let when = dos_time(time);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for entry in entries {
        let options = zip::write::SimpleFileOptions::default()
            .system(zip::System::Unix)
            .unix_permissions(entry.mode)
            .last_modified_time(when)
            .large_file(false);
        match &entry.data {
            None => writer.add_directory(entry.name.as_str(), options).map_err(failed)?,
            Some(data) => {
                let options = options.compression_method(zip::CompressionMethod::Deflated).compression_level(Some(9));
                writer.start_file(entry.name.as_str(), options).map_err(failed)?;
                writer.write_all(data).map_err(|error| format!("couldn't write the zip: {error}"))?;
            }
        }
    }
    Ok(writer.finish().map_err(failed)?.into_inner())
}

/// A zip's time (MS-DOS's, in UTC: 1980 to 2107, to two seconds).
fn dos_time(time: i64) -> zip::DateTime {
    let Ok(when) = jiff::Timestamp::from_second(time) else { return zip::DateTime::default() };
    let at = jiff::tz::Offset::UTC.to_datetime(when);
    let year = at.year().clamp(1980, 2107) as u16;
    zip::DateTime::from_date_and_time(year, at.month() as u8, at.day() as u8, at.hour() as u8, at.minute() as u8, at.second() as u8)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    /// 2 December 2026, 18:30:04 UTC.
    const TIME: i64 = 1_796_236_204;

    #[test]
    fn the_tar_gz_keeps_the_run_bit_and_nobody_owns_it() {
        let program = b"\x7fELF and the rest".repeat(100);
        let packed = tar_gz("huragok", &program, 0o755, TIME).unwrap();
        assert_eq!(packed, tar_gz("huragok", &program, 0o755, TIME).unwrap(), "the same bytes every time");
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&packed[..]));
        let mut entries = archive.entries().unwrap();
        let mut entry = entries.next().unwrap().unwrap();
        assert_eq!(entry.path().unwrap().to_str(), Some("huragok"));
        assert_eq!(entry.header().mode().unwrap(), 0o755);
        assert_eq!((entry.header().uid().unwrap(), entry.header().gid().unwrap()), (0, 0));
        assert_eq!(entry.header().mtime().unwrap(), TIME as u64);
        assert_eq!(&entry.header().as_bytes()[257..263], b"ustar\0", "plain ustar, as the updater reads it");
        let mut inside = Vec::new();
        entry.read_to_end(&mut inside).unwrap();
        assert_eq!(inside, program);
        drop(entry);
        assert!(entries.next().is_none(), "one file");
    }

    #[test]
    fn the_zip_keeps_unix_modes_folders_and_times() {
        let entries = [
            Entry { name: "Huragok.app/".into(), data: None, mode: 0o755 },
            Entry { name: "Huragok.app/Contents/".into(), data: None, mode: 0o755 },
            Entry { name: "Huragok.app/Contents/Info.plist".into(), data: Some(b"<plist/>".to_vec()), mode: 0o644 },
            Entry { name: "Huragok.app/Contents/MacOS/".into(), data: None, mode: 0o755 },
            Entry { name: "Huragok.app/Contents/MacOS/huragok".into(), data: Some(vec![7; 5000]), mode: 0o755 },
        ];
        let packed = zip(&entries, TIME).unwrap();
        assert_eq!(packed, zip(&entries, TIME).unwrap(), "the same bytes every time");
        let mut archive = zip::ZipArchive::new(Cursor::new(&packed)).unwrap();
        assert_eq!(archive.len(), entries.len());
        for (at, expected) in entries.iter().enumerate() {
            let mut file = archive.by_index(at).unwrap();
            assert_eq!(file.name().unwrap(), expected.name);
            let kind = if expected.data.is_some() { 0o100_000 } else { 0o040_000 };
            assert_eq!(file.unix_mode(), Some(kind | expected.mode), "{}", expected.name);
            assert_eq!(file.is_dir(), expected.data.is_none());
            let when = file.last_modified().unwrap();
            assert_eq!((when.year(), when.month(), when.day(), when.hour(), when.minute(), when.second()), (2026, 12, 2, 18, 30, 4));
            if let Some(data) = &expected.data {
                assert_eq!(file.compression(), zip::CompressionMethod::Deflated);
                let mut inside = Vec::new();
                file.read_to_end(&mut inside).unwrap();
                assert_eq!(&inside, data);
            }
        }
    }

    #[test]
    fn a_time_before_1980_is_zips_first() {
        assert_eq!(dos_time(0), zip::DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).unwrap());
        assert_eq!(dos_time(i64::MIN), zip::DateTime::default());
    }
}
