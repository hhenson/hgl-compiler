//! One fixed-size mapping for both rings (#3548). Only atomic words
//! cross this boundary. No ordinary references to shared bytes escape.
#![allow(unsafe_code)]

use super::{Layout, invalid};
use nix::sys::mman::{MapFlags, ProtFlags, mmap, munmap};
use std::fs::File;
use std::io;
use std::num::NonZeroUsize;
use std::os::unix::fs::MetadataExt;
use std::ptr::NonNull;

const SIZE: usize = size_of::<Layout>();

#[cfg(target_os = "linux")]
fn backing() -> io::Result<File> {
    use nix::fcntl::{FallocateFlags, FcntlArg, fallocate, fcntl};
    use nix::sys::memfd::{MFdFlags, memfd_create};
    use std::os::unix::fs::PermissionsExt;

    let file = File::from(memfd_create(
        "hgl",
        MFdFlags::MFD_CLOEXEC | MFdFlags::MFD_ALLOW_SEALING,
    )?);
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    fallocate(&file, FallocateFlags::empty(), 0, SIZE as i64)?;
    fcntl(&file, FcntlArg::F_ADD_SEALS(seals()))?;
    Ok(file)
}

#[cfg(target_os = "linux")]
fn seals() -> nix::fcntl::SealFlag {
    use nix::fcntl::SealFlag as S;
    S::F_SEAL_SHRINK | S::F_SEAL_GROW | S::F_SEAL_SEAL
}

// Darwin has no size seals. Launch only cooperating programs that keep
// this private, unlinked file at its original extent.
#[cfg(target_os = "macos")]
fn backing() -> io::Result<File> {
    use std::io::Write;
    let mut file = tempfile::tempfile()?;
    let zeros = [0; 16384];
    for offset in (0..SIZE).step_by(zeros.len()) {
        file.write_all(&zeros[..zeros.len().min(SIZE - offset)])?;
    }
    Ok(file)
}

pub(super) struct Mapping(NonNull<Layout>);

impl Mapping {
    pub(super) fn create() -> io::Result<(Self, File)> {
        let file = backing()?;
        Ok((Self::open(&file)?, file))
    }

    pub(super) fn open(file: &File) -> io::Result<Self> {
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.len() != SIZE as u64
            || meta.nlink() != 0
            || meta.mode() & 0o777 != 0o600
            || meta.uid() != nix::unistd::geteuid().as_raw()
        {
            return Err(invalid());
        }
        #[cfg(target_os = "linux")]
        {
            use nix::fcntl::{FcntlArg, fcntl};
            if fcntl(file, FcntlArg::F_GET_SEALS)? & seals().bits() != seals().bits() {
                return Err(invalid());
            }
        }
        // SAFETY: the checked extent is fixed for the launch (sealed on
        // Linux), offset zero is page aligned and all access is atomic.
        let ptr = unsafe {
            mmap(
                None,
                NonZeroUsize::new(SIZE).unwrap(),
                ProtFlags::PROT_READ | ProtFlags::PROT_WRITE,
                MapFlags::MAP_SHARED,
                file,
                0,
            )?
        };
        Ok(Self(ptr.cast()))
    }

    pub(super) fn layout(&self) -> &Layout {
        // SAFETY: Layout contains only aligned AtomicU64 words with every
        // bit pattern valid. This borrow cannot outlive the mapping.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: this is the exact range returned by mmap, owned once,
        // and no reference into it survives the last borrow of self.
        let _ = unsafe { munmap(self.0.cast(), SIZE) };
    }
}
