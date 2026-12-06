//! Allocation metadata for regular files on local NTFS volumes.
use std::{
    ffi::c_void,
    fs::{self, DirEntry, File, Metadata, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, RawHandle},
    },
    path::Path,
    ptr::null_mut,
};

const FILE_ATTRIBUTE_SPARSE_FILE: u32 = 0x0000_0200;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const FILE_ATTRIBUTE_COMPRESSED: u32 = 0x0000_0800;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

const VOLUME_NAME_GUID: u32 = 1;
const FILE_NAME_OPENED: u32 = 8;
const FILE_STANDARD_INFO_CLASS: i32 = 1;
const FILE_COMPRESSION_INFO_CLASS: i32 = 8;

#[repr(C)]
#[derive(Default)]
struct FileStandardInfo {
    allocation_size: i64,
    end_of_file: i64,
    number_of_links: u32,
    delete_pending: u8,
    directory: u8,
}

#[repr(C)]
#[derive(Default)]
struct FileCompressionInfo {
    compressed_file_size: i64,
    compression_format: u16,
    compression_unit_shift: u8,
    chunk_shift: u8,
    cluster_shift: u8,
    reserved: [u8; 3],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFinalPathNameByHandleW(handle: RawHandle, path: *mut u16, len: u32, flags: u32) -> u32;
    fn GetVolumeInformationByHandleW(
        handle: RawHandle,
        volume_name: *mut u16,
        volume_name_len: u32,
        serial: *mut u32,
        max_component_len: *mut u32,
        flags: *mut u32,
        filesystem_name: *mut u16,
        filesystem_name_len: u32,
    ) -> i32;
    fn GetFileInformationByHandleEx(
        handle: RawHandle,
        class: i32,
        info: *mut c_void,
        size: u32,
    ) -> i32;
}

fn is_placeholder(metadata: &Metadata) -> bool {
    metadata.file_attributes()
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

pub(super) fn is_link(metadata: &Metadata) -> bool {
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (metadata.is_dir() && is_placeholder(metadata))
}

pub(super) fn child_metadata(entry: &DirEntry, path: &Path) -> io::Result<Metadata> {
    // The Windows directory listing supplies leaf metadata, including
    // recall-on-open flags and a length we can keep if the file disappears.
    let listed = entry.metadata()?;
    if !listed.is_dir() || is_link(&listed) {
        return Ok(listed);
    }
    fs::symlink_metadata(path)
}

pub(super) fn modified(metadata: &Metadata) -> Option<std::time::SystemTime> {
    // Filesystems without a last-write time return a zero FILETIME.
    if metadata.last_write_time() == 0 {
        return None;
    }
    metadata.modified().ok()
}

fn is_local_ntfs(handle: RawHandle) -> bool {
    // A one-unit buffer asks for the required path length. Network shares
    // have no volume GUID path, so this check fails for UNC and mapped shares.
    let mut path = [0_u16; 1];
    // SAFETY: The caller owns the live handle and the buffer has the given size.
    if unsafe {
        GetFinalPathNameByHandleW(
            handle,
            path.as_mut_ptr(),
            path.len() as u32,
            VOLUME_NAME_GUID | FILE_NAME_OPENED,
        )
    } == 0
    {
        return false;
    }

    let mut filesystem = [0_u16; 32];
    // SAFETY: The handle is live and the buffer has the given size. All other
    // outputs are optional.
    let result = unsafe {
        GetVolumeInformationByHandleW(
            handle,
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            filesystem.as_mut_ptr(),
            filesystem.len() as u32,
        )
    };
    result != 0 && filesystem.starts_with(&[b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0])
}

pub(super) fn file_sizes(path: &Path, listed: &Metadata) -> (u64, Option<u64>) {
    let Some((file, metadata)) = open_regular_file(path, listed) else {
        return (listed.len(), None);
    };
    (metadata.len(), allocated(&file, &metadata))
}

fn open_regular_file(path: &Path, listed: &Metadata) -> Option<(File, Metadata)> {
    if is_placeholder(listed) {
        return None;
    }
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
        .open(path)
        .ok()?;
    // Check the opened object as well, since the path may have changed since listing.
    let observed = file.metadata().ok()?;
    if !observed.is_file()
        || is_link(&observed)
        || is_placeholder(&observed)
        || observed.creation_time() != listed.creation_time()
    {
        return None;
    }
    Some((file, observed))
}

fn allocated(file: &File, metadata: &Metadata) -> Option<u64> {
    let handle = file.as_raw_handle();
    if !is_local_ntfs(handle) {
        return None;
    }

    let mut standard = FileStandardInfo::default();
    // SAFETY: The handle is live and the buffer matches FILE_STANDARD_INFO.
    if unsafe {
        GetFileInformationByHandleEx(
            handle,
            FILE_STANDARD_INFO_CLASS,
            (&raw mut standard).cast(),
            size_of::<FileStandardInfo>() as u32,
        )
    } == 0
        || standard.delete_pending != 0
        || standard.directory != 0
        || u64::try_from(standard.end_of_file).ok() != Some(metadata.len())
    {
        return None;
    }
    if metadata.file_attributes() & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) == 0 {
        return u64::try_from(standard.allocation_size).ok();
    }

    // For compressed and sparse streams, query the storage actually allocated
    // to the stream (MS-FSA 2.1.5.12.8 FileCompressionInformation).
    let mut compression = FileCompressionInfo::default();
    // SAFETY: The handle is live and the buffer matches FILE_COMPRESSION_INFO.
    if unsafe {
        GetFileInformationByHandleEx(
            handle,
            FILE_COMPRESSION_INFO_CLASS,
            (&raw mut compression).cast(),
            size_of::<FileCompressionInfo>() as u32,
        )
    } == 0
    {
        return None;
    }
    u64::try_from(compression.compressed_file_size).ok()
}
