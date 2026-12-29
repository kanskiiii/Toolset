//! Lists a folder the way Windows Explorer can't: with the space each file takes on the drive and its number there.
//!
//! Opens folders only, and only with the right to list them. A test holds this file to that.
use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY, FileIdBothDirectoryInfo, GetFileInformationByHandleEx,
};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW};
use windows::core::HSTRING;

pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub attributes: u32,
    /// Its length, and what it takes on the drive. They differ when Windows compresses it.
    pub length: u64,
    pub stored: u64,
    /// The same for every name of one file. 0 if unknown.
    pub id: u64,
}

/// Leaves out links, because what they lead to is counted where it really is.
pub fn list(path: &Path, each: impl FnMut(Entry)) -> io::Result<()> {
    // One for each worker, because a drive has hundreds of thousands of folders. u64, because the entries start at a multiple of 8.
    thread_local!(static BUFFER: RefCell<Vec<u64>> = RefCell::new(vec![0; 8192]));
    BUFFER.with_borrow_mut(|buffer| fill(path, buffer, each))
}

fn fill(path: &Path, buffer: &mut [u64], mut each: impl FnMut(Entry)) -> io::Result<()> {
    let folder = OpenOptions::new().access_mode(FILE_LIST_DIRECTORY.0).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(path)?;
    let head = std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
    let mut first = true;
    loop {
        if let Err(e) = unsafe { GetFileInformationByHandleEx(HANDLE(folder.as_raw_handle()), FileIdBothDirectoryInfo, buffer.as_mut_ptr().cast(), (buffer.len() * 8) as u32) } {
            return match e.code() {
                c if c == ERROR_NO_MORE_FILES.to_hresult() => Ok(()),
                // Some memory cards and network drives can't answer this. They still have the ordinary list.
                c if first && c != ERROR_ACCESS_DENIED.to_hresult() => plain(path, each),
                _ => Err(e.into()),
            };
        }
        first = false;
        let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), buffer.len() * 8) };
        let mut at = 0;
        loop {
            if at + size_of::<FILE_ID_BOTH_DIR_INFO>() > bytes.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let info: FILE_ID_BOTH_DIR_INFO = unsafe { bytes.as_ptr().add(at).cast::<FILE_ID_BOTH_DIR_INFO>().read_unaligned() };
            let name = bytes.get(at + head..at + head + info.FileNameLength as usize).ok_or(io::ErrorKind::InvalidData)?;
            let name: Vec<u16> = name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let name = String::from_utf16_lossy(&name);
            // For a link this field holds its kind, and this bit says that it stands for another place.
            let link = info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && info.EaSize & 0x2000_0000 != 0;
            if name != "." && name != ".." && !link {
                each(Entry {
                    name,
                    dir: info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
                    attributes: info.FileAttributes,
                    length: info.EndOfFile.max(0) as u64,
                    stored: info.AllocationSize.max(0) as u64,
                    id: info.FileId as u64,
                });
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            at += info.NextEntryOffset as usize;
        }
    }
}

fn plain(path: &Path, mut each: impl FnMut(Entry)) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    for entry in std::fs::read_dir(path)?.flatten() {
        let (Ok(kind), Ok(meta)) = (entry.file_type(), entry.metadata()) else { continue };
        if !kind.is_symlink() {
            each(Entry { name: entry.file_name().to_string_lossy().into(), dir: kind.is_dir(), attributes: meta.file_attributes(), length: meta.len(), stored: meta.len(), id: 0 });
        }
    }
    Ok(())
}

/// What Windows calls files with this ending, in the user's language.
pub fn describe(ending: &str) -> String {
    let mut info = SHFILEINFOW::default();
    unsafe {
        SHGetFileInfoW(&HSTRING::from(format!("x.{ending}")), FILE_ATTRIBUTE_NORMAL, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES);
    }
    let end = info.szTypeName.iter().position(|&c| c == 0).unwrap_or(info.szTypeName.len());
    String::from_utf16_lossy(&info.szTypeName[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_file_can_only_look() {
        let code = include_str!("dirlist.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!(code.matches("OpenOptions::new()").count(), 1);
        assert!(code.contains("OpenOptions::new().access_mode(FILE_LIST_DIRECTORY.0).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(path)"));
        for word in [".write(", ".append(", ".truncate(", ".create", "remove", "delete", "rename", "GENERIC", "SetFile", "MoveFile", "CopyFile", "Command"] {
            assert!(!code.contains(word), "{word}");
        }
        assert!(code.split("fs::").skip(1).all(|a| ["OpenOptions;", "OpenOptionsExt", "MetadataExt;", "read_dir("].iter().any(|ok| a.starts_with(ok))));
    }

    #[test]
    fn a_folder_is_listed_with_sizes_and_second_names() {
        let top = std::env::temp_dir().join(format!("dirlist-{}", std::process::id()));
        std::fs::create_dir_all(top.join("żółw")).unwrap();
        std::fs::write(top.join("a.bin"), vec![1; 100_000]).unwrap();
        std::fs::hard_link(top.join("a.bin"), top.join("b.bin")).unwrap();
        // More than fits in one answer.
        (0..1500).for_each(|i| std::fs::write(top.join(format!("a quite long name to fill the buffer {i}.txt")), "").unwrap());
        let mut all = vec![];
        list(&top, |e| all.push(e)).unwrap();
        assert_eq!(all.len(), 1503);
        let get = |n: &str| all.iter().find(|e| e.name == n).unwrap();
        assert!(get("żółw").dir && !get("a.bin").dir);
        assert_eq!((get("a.bin").length, get("a.bin").id), (100_000, get("b.bin").id));
        assert!(get("a.bin").stored >= 100_000 && get("a.bin").stored < 200_000);
        let mut simple = 0;
        plain(&top, |_| simple += 1).unwrap();
        assert_eq!(simple, 1503);
        assert!(list(&top.join("nothing"), |_| ()).is_err());
        assert!(!describe("dll").is_empty() && !describe("nosuchending").is_empty());
        std::fs::remove_dir_all(&top).unwrap();
    }
}
