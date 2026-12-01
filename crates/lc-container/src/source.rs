use crate::{Error, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Mutex;
pub trait ByteSource {
    fn len(&self) -> Result<u64>;
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()>;
    /// Read the listed ranges in order into one buffer of their combined length.
    fn read_ranges(&self, ranges: &[(u64, usize)], buffer: &mut [u8]) -> Result<()> {
        let mut remaining = buffer;
        for &(offset, len) in ranges {
            let (out, rest) = remaining.split_at_mut_checked(len).ok_or(Error::Limit)?;
            self.read_at(offset, out)?;
            remaining = rest;
        }
        if !remaining.is_empty() {
            return Err(Error::Corrupt("묶음 읽기 길이 불일치"));
        }
        Ok(())
    }
    /// Optional cache hint. Normal reads must still validate the source bytes.
    fn prefetch(&self, _ranges: &mut dyn Iterator<Item = (u64, usize)>) {}
    fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }
}
pub struct FileSource {
    file: Mutex<File>,
    len: u64,
}
impl FileSource {
    /// Unchanged entries are copied from this handle again when saving, so the
    /// bytes must not change underneath it. On Windows other processes may
    /// read the file and rename or replace it (our own atomic save does), but
    /// cannot write into it while it is open.
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_SHARE_READ: u32 = 0x1;
            const FILE_SHARE_DELETE: u32 = 0x4;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .open(path)?
        };
        #[cfg(not(windows))]
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Self {
            file: Mutex::new(file),
            len,
        })
    }
}
impl ByteSource for FileSource {
    fn len(&self) -> Result<u64> {
        Ok(self.len)
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        if offset
            .checked_add(buffer.len() as u64)
            .ok_or(Error::Limit)?
            > self.len
        {
            return Err(Error::Corrupt("파일 범위 초과"));
        }
        let mut file = self
            .file
            .lock()
            .map_err(|_| Error::Corrupt("파일 잠금 오류"))?;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(buffer)?;
        Ok(())
    }
}
impl ByteSource for Vec<u8> {
    fn len(&self) -> Result<u64> {
        Ok(self.len() as u64)
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let start = usize::try_from(offset).map_err(|_| Error::Limit)?;
        buffer.copy_from_slice(crate::slice(self, start, buffer.len())?);
        Ok(())
    }
}
impl ByteSource for Box<dyn ByteSource> {
    fn len(&self) -> Result<u64> {
        self.as_ref().len()
    }
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        self.as_ref().read_at(offset, buffer)
    }
    fn read_ranges(&self, ranges: &[(u64, usize)], buffer: &mut [u8]) -> Result<()> {
        self.as_ref().read_ranges(ranges, buffer)
    }
    fn prefetch(&self, ranges: &mut dyn Iterator<Item = (u64, usize)>) {
        self.as_ref().prefetch(ranges);
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Segment {
    CopyRange { offset: u64, len: u64 },
    Bytes(Vec<u8>),
}
#[derive(Debug, PartialEq, Eq)]
pub struct SavePlan {
    pub segments: Vec<Segment>,
}
impl SavePlan {
    pub fn unchanged(len: u64) -> Self {
        Self {
            segments: vec![Segment::CopyRange { offset: 0, len }],
        }
    }
    pub fn write(&self, source: &dyn ByteSource, output: &mut impl Write) -> Result<()> {
        let mut buffer = [0u8; 65536];
        for segment in &self.segments {
            match segment {
                Segment::Bytes(bytes) => output.write_all(bytes)?,
                Segment::CopyRange { offset, len } => {
                    if offset.checked_add(*len).ok_or(Error::Limit)? > source.len()? {
                        return Err(Error::Corrupt("저장 범위 오류"));
                    }
                    let mut position = *offset;
                    let mut remaining = *len;
                    while remaining > 0 {
                        let n = remaining.min(buffer.len() as u64) as usize;
                        source.read_at(position, &mut buffer[..n])?;
                        output.write_all(&buffer[..n])?;
                        position += n as u64;
                        remaining -= n as u64;
                    }
                }
            }
        }
        Ok(())
    }
}

impl SavePlan {
    /// Stream to an exclusive temporary sibling, flush it to disk, then rename.
    /// The destination changes only after every source range was copied.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn write_atomic(
        &self,
        source: &dyn ByteSource,
        path: impl AsRef<std::path::Path>,
    ) -> Result<()> {
        self.write_atomic_with(source, path.as_ref(), |temporary, destination| {
            std::fs::rename(temporary, destination)?;
            Ok(())
        })
    }

    /// Publish a complete new file without replacing an existing path, even
    /// if another process creates the destination while the copy is written.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn write_atomic_new(
        &self,
        source: &dyn ByteSource,
        path: impl AsRef<std::path::Path>,
    ) -> Result<()> {
        self.write_atomic_with(source, path.as_ref(), |temporary, destination| {
            std::fs::hard_link(temporary, destination)?;
            Ok(())
        })
    }

    /// Publish a fully written and synchronized temporary sibling. The caller
    /// supplies the final filesystem operation and any destination check.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn write_atomic_with(
        &self,
        source: &dyn ByteSource,
        destination: &std::path::Path,
        publish: impl FnOnce(&std::path::Path, &std::path::Path) -> Result<()>,
    ) -> Result<()> {
        use std::fs::{OpenOptions, remove_file};
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        struct Temporary(std::path::PathBuf);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = remove_file(&self.0);
            }
        }
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let mut temporary = None;
        for _ in 0..128 {
            let name = format!(
                ".leafcanvas-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let candidate = parent.join(name);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(file) => {
                    temporary = Some((Temporary(candidate), file));
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let (temporary, mut file) = temporary.ok_or_else(|| {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "임시 파일 생성 실패",
            ))
        })?;
        self.write(source, &mut file)?;
        file.sync_all()?;
        drop(file);
        publish(&temporary.0, destination)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn atomic_new_copy_does_not_replace_a_destination_created_during_write() {
        struct RacingInput<'a>(&'a std::path::Path);
        impl ByteSource for RacingInput<'_> {
            fn len(&self) -> Result<u64> {
                Ok(4)
            }
            fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
                assert_eq!(offset, 0);
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(self.0)?
                    .write_all(b"concurrent")?;
                buffer.copy_from_slice(b"copy");
                Ok(())
            }
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("lc-no-replace-{}-{stamp}", std::process::id()));
        let result = SavePlan::unchanged(4).write_atomic_new(&RacingInput(&path), &path);
        let observed = std::fs::read(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(
            matches!(result, Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists)
        );
        assert_eq!(observed.unwrap(), b"concurrent");
    }

    #[cfg(windows)]
    #[test]
    fn open_source_blocks_outside_writes_but_allows_reads_and_replace() {
        let dir = std::env::temp_dir().join(format!("lc-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.bin");
        std::fs::write(&path, b"original").unwrap();
        let source = FileSource::open(&path).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        // An atomic replace by rename still works and the open handle keeps
        // reading the bytes it was opened on.
        let other = dir.join("other.bin");
        std::fs::write(&other, b"replaced").unwrap();
        std::fs::rename(&other, &path).unwrap();
        let mut buffer = [0; 8];
        source.read_at(0, &mut buffer).unwrap();
        assert_eq!(&buffer, b"original");
        drop(source);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
