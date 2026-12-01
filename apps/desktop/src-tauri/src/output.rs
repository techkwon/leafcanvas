use lc_container::{Error, Result};
use std::{path::Path, time::SystemTime};

#[derive(PartialEq, Eq)]
pub(crate) enum OutputVersion {
    Missing,
    Existing {
        size: u64,
        modified: SystemTime,
        identity: Option<(u64, [u8; 16])>,
        change_time: Option<i64>,
    },
}

impl OutputVersion {
    pub(crate) fn read(path: &Path) -> std::io::Result<Self> {
        let (metadata, identity, change_time) = match open_attributes(path) {
            Ok(file) => (
                file.metadata()?,
                file_identity(&file),
                file_change_time(&file),
            ),
            Err(_) => match std::fs::symlink_metadata(path) {
                Ok(metadata) => (metadata, None, None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Self::Missing);
                }
                Err(error) => return Err(error),
            },
        };
        if !metadata.is_file() {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        Ok(Self::Existing {
            size: metadata.len(),
            modified: metadata.modified()?,
            identity,
            change_time,
        })
    }

    pub(crate) fn publish(&self, temporary: &Path, path: &Path) -> Result<()> {
        if Self::read(path).as_ref().ok() != Some(self) {
            return Err(Error::OutputChanged);
        }
        match self {
            Self::Missing => move_new(temporary, path)?,
            Self::Existing { .. } => std::fs::rename(temporary, path)?,
        }
        Ok(())
    }

    pub(crate) fn publish_copy(&self, temporary: &Path, path: &Path) -> Result<()> {
        if *self != Self::Missing {
            return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into());
        }
        self.publish(temporary, path)
    }
}

#[cfg(windows)]
fn open_attributes(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn file_identity(file: &std::fs::File) -> Option<(u64, [u8; 16])> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx},
    };
    let mut info = FILE_ID_INFO::default();
    // The file keeps the attribute handle live. FileIdInfo writes one
    // FILE_ID_INFO into this sized, owned buffer.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    }
    .ok()?;
    (info.FileId.Identifier != [0; 16]).then_some((info.VolumeSerialNumber, info.FileId.Identifier))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn file_change_time(file: &std::fs::File) -> Option<i64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx},
    };
    let mut info = FILE_BASIC_INFO::default();
    // FileBasicInfo writes into this buffer while the attribute handle is live.
    // Restoring LastWriteTime after an edit can still advance ChangeTime.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&mut info as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    }
    .ok()?;
    (info.ChangeTime > 0).then_some(info.ChangeTime)
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn move_new(temporary: &Path, path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{Win32::Storage::FileSystem::MoveFileW, core::PCWSTR};
    let source = std::fs::canonicalize(temporary)?;
    let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let target = source.with_file_name(name);
    let source: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
    let target: Vec<_> = target.as_os_str().encode_wide().chain([0]).collect();
    // Both terminated paths remain live during the synchronous call. MoveFileW
    // refuses an existing destination, including on volumes without hard links.
    unsafe { MoveFileW(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr())) }
        .map_err(std::io::Error::other)
}

#[cfg(all(test, windows))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lc_container::{ByteSource, SavePlan};

    struct ConcurrentEdit<'a>(&'a Path);
    impl ByteSource for ConcurrentEdit<'_> {
        fn len(&self) -> Result<u64> {
            Ok(4)
        }

        fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
            assert_eq!(offset, 0);
            std::fs::write(self.0, b"other program")?;
            buffer.copy_from_slice(b"edit");
            Ok(())
        }
    }

    #[test]
    fn staged_document_save_preserves_a_changed_or_new_target() {
        let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let parent =
            std::env::temp_dir().join(format!("lc-guarded-save-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        for initially_exists in [false, true] {
            let path = parent.join("copy.numbers");
            if initially_exists {
                std::fs::write(&path, b"previous").unwrap();
            }
            let selected = OutputVersion::read(&path).unwrap();
            let result = SavePlan::unchanged(4).write_atomic_with(
                &ConcurrentEdit(&path),
                &path,
                |temporary, output| selected.publish(temporary, output),
            );
            assert!(matches!(result, Err(Error::OutputChanged)));
            assert_eq!(std::fs::read(&path).unwrap(), b"other program");
            assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::remove_dir(&parent).unwrap();
    }

    #[test]
    fn publishes_a_new_copy_without_replacing_an_existing_file() {
        let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let parent =
            std::env::temp_dir().join(format!("lc-save-copy-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        let existing = parent.join("기존 사본.key");
        let fresh = parent.join("새 사본.key");
        let staged = parent.join("staged.tmp");
        std::fs::write(&existing, b"original").unwrap();
        std::fs::write(&staged, b"edited").unwrap();

        let version = OutputVersion::read(&existing).unwrap();
        assert!(matches!(version.publish_copy(&staged, &existing),
            Err(Error::Io(cause)) if cause.kind() == std::io::ErrorKind::AlreadyExists));
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");
        assert_eq!(std::fs::read(&staged).unwrap(), b"edited");

        OutputVersion::read(&fresh)
            .unwrap()
            .publish_copy(&staged, &fresh)
            .unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"edited");
        assert!(!staged.exists());
        std::fs::remove_file(&existing).unwrap();
        std::fs::remove_file(&fresh).unwrap();
        std::fs::remove_dir(&parent).unwrap();
    }

    #[test]
    fn detects_replacement_with_the_same_length_and_modified_time() {
        let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let parent =
            std::env::temp_dir().join(format!("lc-save-id-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        let path = parent.join("copy.numbers");
        let incoming = parent.join("external.numbers");
        let staged = parent.join("staged.numbers");
        std::fs::write(&path, b"previous").unwrap();
        std::fs::write(&incoming, b"incoming").unwrap();
        std::fs::write(&staged, b"edit").unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::File::options()
            .write(true)
            .open(&incoming)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let selected = OutputVersion::read(&path).unwrap();
        if let OutputVersion::Existing {
            size,
            modified,
            identity: Some(identity),
            ..
        } = &selected
        {
            std::fs::rename(&incoming, &path).unwrap();
            assert!(matches!(
                OutputVersion::read(&path).unwrap(),
                OutputVersion::Existing {
                    size: current_size,
                    modified: current_modified,
                    identity: Some(current_identity),
                    ..
                }
                    if current_size == *size
                        && current_modified == *modified
                        && current_identity != *identity
            ));
            assert!(matches!(
                selected.publish(&staged, &path),
                Err(Error::OutputChanged)
            ));
            assert_eq!(std::fs::read(&path).unwrap(), b"incoming");
            eprintln!("Windows file identity distinguished the replacement");
        }
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn preserves_an_in_place_edit_with_the_same_length_and_modified_time() {
        use std::io::Write;

        let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let parent =
            std::env::temp_dir().join(format!("lc-save-change-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        let path = parent.join("copy.numbers");
        let staged = parent.join("staged.numbers");
        std::fs::write(&path, b"previous").unwrap();
        let selected = OutputVersion::read(&path).unwrap();
        let OutputVersion::Existing {
            identity,
            change_time: Some(original_change_time),
            ..
        } = selected
        else {
            eprintln!("Temporary volume did not report a Windows change time");
            std::fs::remove_file(&path).unwrap();
            std::fs::remove_dir(&parent).unwrap();
            return;
        };
        std::fs::write(&staged, b"edit").unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        let modified = metadata.modified().unwrap();

        // Separate the two changes even when the system clock ticks coarsely.
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .write_all(b"incoming")
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let current = std::fs::metadata(&path).unwrap();
        assert_eq!(current.len(), metadata.len());
        assert_eq!(current.modified().unwrap(), modified);
        assert!(matches!(
            OutputVersion::read(&path).unwrap(),
            OutputVersion::Existing { identity: current_identity, change_time: Some(current_change_time), .. }
                if current_identity == identity && current_change_time != original_change_time
        ));

        let result = selected.publish(&staged, &path);
        let saved = std::fs::read(&path).unwrap();
        let staged_remains = staged.exists();
        std::fs::remove_file(&path).unwrap();
        if staged_remains {
            std::fs::remove_file(&staged).unwrap();
        }
        std::fs::remove_dir(&parent).unwrap();
        assert!(matches!(result, Err(Error::OutputChanged)));
        assert_eq!(saved, b"incoming");
        assert!(staged_remains);
    }
}
