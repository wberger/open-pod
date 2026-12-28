// SPDX-License-Identifier: GPL-3.0-or-later
//! The data track's ISO 9660 file system (ECMA-119), read straight from the BIN file.
//!
//! ```text
//! sector 16   primary volume descriptor: "CD001", the root directory's record
//! sector …    directories: records of name, extent (first sector, size) and flags
//! sector …    files: one extent each, sector after sector
//! ```
//!
//! Only what a game disc of the 1990s uses: level 1 names (`DATA.EXE;1`), no Joliet or Rock
//! Ridge, files in one extent.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::path::Path;

use crate::{DiscError, SectorSize, Track, TrackKind};

/// A logical sector's user data.
pub const SECTOR: usize = 2048;
/// Where the volume descriptors start, after the system area.
const FIRST_DESCRIPTOR: u32 = 16;
/// Volume descriptor types.
const PRIMARY_DESCRIPTOR: u8 = 1;
const LAST_DESCRIPTOR: u8 = 255;
/// Every volume descriptor's identifier, after its type byte.
const STANDARD_ID: &[u8] = b"CD001";
/// The root directory's record in the primary volume descriptor.
const ROOT_RECORD: usize = 156;
/// A directory record's fixed part, before the name.
const RECORD_HEADER: usize = 33;
/// A directory record's fields: the extent's first sector and size (both-endian, little-endian
/// first), the flags, the name's length.
const EXTENT_SECTOR: usize = 2;
const EXTENT_SIZE: usize = 10;
const RECORD_FLAGS: usize = 25;
const NAME_LENGTH: usize = 32;
/// A directory record's flag: the entry is a directory.
const DIRECTORY_FLAG: u8 = 0x02;
/// Sectors read at once while copying.
const SECTORS_PER_READ: usize = 32;

/// A run of sectors: a file's or a directory's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    /// The first logical sector.
    pub sector: u32,
    /// Bytes.
    pub size: u32,
}

/// A directory's entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name without its version (`;1`) or a lone trailing dot.
    pub name: String,
    /// Where its data is.
    pub extent: Extent,
    /// A directory, else a file.
    pub kind: EntryKind,
}

/// A file or a directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// Data.
    File,
    /// More entries.
    Directory,
}

/// An ISO 9660 file system in a data track.
pub struct Iso9660 {
    file: File,
    /// The track's first byte in the file.
    start: u64,
    sector: SectorSize,
    root: Extent,
}

impl Iso9660 {
    /// Opens the file system of `track`, stored in `path`.
    pub fn open(path: &Path, track: &Track) -> Result<Self, DiscError> {
        let TrackKind::Data(sector) = track.kind else {
            return Err(DiscError::NotIso9660);
        };
        let mut iso = Self {
            file: File::open(path)?,
            start: track.start,
            sector,
            root: Extent { sector: 0, size: 0 },
        };
        iso.root = iso.primary_root()?;
        Ok(iso)
    }

    /// The root directory from the primary volume descriptor.
    fn primary_root(&mut self) -> Result<Extent, DiscError> {
        let mut descriptor = [0; SECTOR];
        for sector in FIRST_DESCRIPTOR.. {
            self.read_sectors(sector, &mut descriptor)
                .map_err(|_| DiscError::NotIso9660)?;
            if &descriptor[1..=5] != STANDARD_ID {
                return Err(DiscError::NotIso9660);
            }
            match descriptor[0] {
                PRIMARY_DESCRIPTOR => {
                    let record = &descriptor[ROOT_RECORD..];
                    return Ok(extent_of(record));
                }
                LAST_DESCRIPTOR => break,
                _ => {}
            }
        }
        Err(DiscError::NotIso9660)
    }

    /// Fills `buffer` (whole sectors) from logical sector `first` on.
    fn read_sectors(&mut self, first: u32, buffer: &mut [u8]) -> Result<(), DiscError> {
        let stride = self.sector.bytes();
        let offset = self.sector.data_offset();
        let count = buffer.len() / SECTOR;
        self.file
            .seek(SeekFrom::Start(self.start + u64::from(first) * stride))?;

        match self.sector {
            SectorSize::Cooked => self.file.read_exact(buffer)?,
            SectorSize::Raw => {
                // Raw sectors: the user data between header and error correction, one by one.
                let mut raw = vec![0; count * stride as usize];
                self.file.read_exact(&mut raw)?;
                for (data, sector) in buffer
                    .as_chunks_mut::<SECTOR>()
                    .0
                    .iter_mut()
                    .zip(raw.chunks_exact(stride as usize))
                {
                    data.copy_from_slice(&sector[offset as usize..offset as usize + SECTOR]);
                }
            }
        }
        Ok(())
    }

    /// The root directory's entries.
    pub fn root(&mut self) -> Result<Vec<Entry>, DiscError> {
        self.read_dir(self.root)
    }

    /// A directory's entries, without `.` and `..`.
    pub fn read_dir(&mut self, extent: Extent) -> Result<Vec<Entry>, DiscError> {
        let mut data = vec![0; extent.size.div_ceil(SECTOR as u32) as usize * SECTOR];
        self.read_sectors(extent.sector, &mut data)?;

        // Records never cross a sector: a zero length means the rest of the sector is unused.
        let mut entries = Vec::new();
        let mut at = 0;
        while at < extent.size as usize {
            let length = usize::from(data[at]);
            if length == 0 {
                at = (at / SECTOR + 1) * SECTOR;
                continue;
            }
            let record = data
                .get(at..at + length)
                .filter(|record| record.len() > RECORD_HEADER)
                .ok_or(DiscError::NotIso9660)?;
            at += length;

            let name_length = usize::from(record[NAME_LENGTH]);
            let name = record
                .get(RECORD_HEADER..RECORD_HEADER + name_length)
                .ok_or(DiscError::NotIso9660)?;
            // `.` and `..` are the bytes 0 and 1.
            if matches!(name, [0 | 1]) {
                continue;
            }
            entries.push(Entry {
                name: plain_name(name),
                extent: extent_of(record),
                kind: if record[RECORD_FLAGS] & DIRECTORY_FLAG == 0 {
                    EntryKind::File
                } else {
                    EntryKind::Directory
                },
            });
        }
        Ok(entries)
    }

    /// The entry at `path` (`/`-separated, case ignored).
    pub fn find(&mut self, path: &str) -> Result<Option<Entry>, DiscError> {
        let mut entries = self.root()?;
        let mut found = None;
        for part in path.split('/').filter(|part| !part.is_empty()) {
            if let Some(Entry {
                kind: EntryKind::Directory,
                extent,
                ..
            }) = found
            {
                entries = self.read_dir(extent)?;
            } else if found.is_some() {
                return Ok(None);
            }
            found = entries
                .iter()
                .find(|entry| entry.name.eq_ignore_ascii_case(part))
                .cloned();
            if found.is_none() {
                return Ok(None);
            }
        }
        Ok(found)
    }

    /// Every file below a directory, with its path relative to it (`BINARY/CARS/X.BV3`).
    pub fn files_below(&mut self, directory: Extent) -> Result<Vec<(String, Entry)>, DiscError> {
        let mut files = Vec::new();
        let mut pending = vec![(String::new(), directory)];
        while let Some((prefix, extent)) = pending.pop() {
            for entry in self.read_dir(extent)? {
                let path = format!("{prefix}{}", entry.name);
                match entry.kind {
                    EntryKind::File => files.push((path, entry)),
                    EntryKind::Directory => pending.push((format!("{path}/"), entry.extent)),
                }
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(files)
    }

    /// Writes a file's data to `out`, telling `copied` each written count of bytes; `copied` may
    /// stop it, the file then incomplete.
    pub fn copy(
        &mut self,
        file: &Entry,
        out: &mut impl Write,
        copied: &mut impl FnMut(u64) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, DiscError> {
        let mut buffer = vec![0; SECTORS_PER_READ * SECTOR];
        let mut sector = file.extent.sector;
        let mut left = file.extent.size as usize;
        while left > 0 {
            let sectors = left.div_ceil(SECTOR).min(SECTORS_PER_READ);
            let chunk = &mut buffer[..sectors * SECTOR];
            self.read_sectors(sector, chunk)?;

            let used = left.min(chunk.len());
            out.write_all(&chunk[..used])?;
            left -= used;
            sector += sectors as u32;
            if copied(used as u64).is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }
}

/// A directory record's extent: the little-endian halves of its both-endian fields.
fn extent_of(record: &[u8]) -> Extent {
    let le = |at: usize| {
        u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
    };
    Extent {
        sector: le(EXTENT_SECTOR),
        size: le(EXTENT_SIZE),
    }
}

/// `README.TXT;1` → `README.TXT`, `NOEXT.;1` → `NOEXT`.
fn plain_name(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    let name = name.split_once(';').map_or(&*name, |(name, _)| name);
    name.strip_suffix('.').unwrap_or(name).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cue::{RAW_DATA_OFFSET, RAW_SECTOR};

    /// A raw sector's parts around the user data: sync and header, then error correction.
    const RAW_HEAD: usize = RAW_DATA_OFFSET as usize;
    const RAW_TAIL: usize = RAW_SECTOR as usize - RAW_HEAD - SECTOR;

    /// A directory record.
    fn record(name: &[u8], sector: u32, size: u32, flags: u8) -> Vec<u8> {
        let length = RECORD_HEADER + name.len() + (1 - name.len() % 2);
        let mut record = vec![0; length];
        record[0] = length as u8;
        let both = |record: &mut [u8], at: usize, value: u32| {
            record[at..at + 4].copy_from_slice(&value.to_le_bytes());
            record[at + 4..at + 8].copy_from_slice(&value.to_be_bytes());
        };
        both(&mut record, EXTENT_SECTOR, sector);
        both(&mut record, EXTENT_SIZE, size);
        record[RECORD_FLAGS] = flags;
        record[NAME_LENGTH] = name.len() as u8;
        record[RECORD_HEADER..RECORD_HEADER + name.len()].copy_from_slice(name);
        record
    }

    /// A small file system of user-data sectors:
    /// `/README.TXT;1`, `/DATA/BINARY/` holding `NOEXT.;1` of 5000 bytes over three sectors.
    fn image() -> (Vec<[u8; SECTOR]>, Vec<u8>) {
        let mut sectors = vec![[0; SECTOR]; 25];
        let mut descriptor = [0; SECTOR];
        descriptor[0] = PRIMARY_DESCRIPTOR;
        descriptor[1..6].copy_from_slice(STANDARD_ID);
        let root = record(&[0], 18, SECTOR as u32, DIRECTORY_FLAG);
        descriptor[ROOT_RECORD..ROOT_RECORD + root.len()].copy_from_slice(&root);
        sectors[FIRST_DESCRIPTOR as usize] = descriptor;
        sectors[17][0] = LAST_DESCRIPTOR;
        sectors[17][1..6].copy_from_slice(STANDARD_ID);

        let directory = |records: &[Vec<u8>]| {
            let mut sector = [0; SECTOR];
            let bytes = records.concat();
            sector[..bytes.len()].copy_from_slice(&bytes);
            sector
        };
        let dot = |sector| record(&[0], sector, SECTOR as u32, DIRECTORY_FLAG);
        let dotdot = |sector| record(&[1], sector, SECTOR as u32, DIRECTORY_FLAG);
        sectors[18] = directory(&[
            dot(18),
            dotdot(18),
            record(b"DATA", 19, SECTOR as u32, DIRECTORY_FLAG),
            record(b"README.TXT;1", 21, 3, 0),
        ]);
        sectors[19] = directory(&[
            dot(19),
            dotdot(18),
            record(b"BINARY", 20, SECTOR as u32, DIRECTORY_FLAG),
        ]);
        sectors[20] = directory(&[dot(20), dotdot(19), record(b"NOEXT.;1", 22, 5000, 0)]);
        sectors[21][..3].copy_from_slice(b"hi\n");

        let content: Vec<u8> = (0..5000).map(|i| (i % 251) as u8).collect();
        for (i, chunk) in content.chunks(SECTOR).enumerate() {
            sectors[22 + i][..chunk.len()].copy_from_slice(chunk);
        }
        (sectors, content)
    }

    /// Writes the image as a track file, `lead` bytes after the file's start.
    fn track_file(
        name: &str,
        sector: SectorSize,
        lead: usize,
    ) -> (std::path::PathBuf, Track, Vec<u8>) {
        let (sectors, content) = image();
        let mut bytes = vec![0xAA; lead];
        for data in &sectors {
            if sector == SectorSize::Raw {
                bytes.extend_from_slice(&[0xEE; RAW_HEAD]);
            }
            bytes.extend_from_slice(data);
            if sector == SectorSize::Raw {
                bytes.extend_from_slice(&[0xEE; RAW_TAIL]);
            }
        }
        let path = std::env::temp_dir().join(format!("open-pod-iso-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let track = Track {
            number: 1,
            kind: TrackKind::Data(sector),
            file: name.to_owned(),
            start: lead as u64,
            end: None,
        };
        (path, track, content)
    }

    fn reads_files(sector: SectorSize, lead: usize) {
        let (path, track, content) = track_file(&format!("{sector:?}{lead}"), sector, lead);
        let mut iso = Iso9660::open(&path, &track).unwrap();

        let names: Vec<_> = iso
            .root()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(names, ["DATA", "README.TXT"]);

        let data = iso.find("data").unwrap().unwrap();
        assert_eq!(data.kind, EntryKind::Directory);
        let files = iso.files_below(data.extent).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "BINARY/NOEXT");

        let mut out = Vec::new();
        let mut total = 0;
        let flow = iso.copy(&files[0].1, &mut out, &mut |bytes| {
            total += bytes;
            ControlFlow::Continue(())
        });
        assert_eq!(flow.unwrap(), ControlFlow::Continue(()));
        assert_eq!((out, total), (content, 5000));
        let stopped = iso.copy(
            &files[0].1,
            &mut Vec::new(),
            &mut |_| ControlFlow::Break(()),
        );
        assert_eq!(stopped.unwrap(), ControlFlow::Break(()));

        assert_eq!(
            iso.find("DATA/BINARY/noext").unwrap().unwrap().extent.size,
            5000
        );
        assert_eq!(iso.find("README.TXT/X").unwrap(), None);
        assert_eq!(iso.find("MISSING").unwrap(), None);

        // Windows keeps an open file: closed before it goes.
        drop(iso);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn raw_sectors() {
        reads_files(SectorSize::Raw, 0);
    }

    #[test]
    fn cooked_sectors_after_other_tracks() {
        reads_files(SectorSize::Cooked, 4096);
    }

    #[test]
    fn not_iso9660() {
        let path = std::env::temp_dir().join(format!("open-pod-iso-{}-zero", std::process::id()));
        std::fs::write(&path, vec![0; 20 * SECTOR]).unwrap();
        let track = Track {
            number: 1,
            kind: TrackKind::Data(SectorSize::Cooked),
            file: String::new(),
            start: 0,
            end: None,
        };
        assert!(matches!(
            Iso9660::open(&path, &track),
            Err(DiscError::NotIso9660)
        ));
        std::fs::remove_file(path).unwrap();
    }
}
