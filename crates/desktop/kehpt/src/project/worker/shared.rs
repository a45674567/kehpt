//! The worker creates the only writable slot. No caller-supplied path or
//! descriptor is used as a destination. The reverse direction of the
//! private request socket carries one handle, never a preview request.
use image::RgbImage;
use rustix::{
    fs::{fcntl_add_seals, memfd_create, MemfdFlags, SealFlags},
    net::{sendmsg, SendAncillaryBuffer, SendAncillaryMessage, SendFlags},
};
use std::{
    fs::File,
    io::{self, IoSlice},
    mem::MaybeUninit,
    os::{fd::AsFd, unix::fs::FileExt},
};

pub(super) fn offer() -> io::Result<File> {
    let fd = memfd_create(
        "kehpt-preview",
        MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
    )?;
    let file = File::from(fd);
    file.set_len(kehpt_render::PREVIEW_SLOT_BYTES)?;
    fcntl_add_seals(&file, SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL)?;
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let rights = [file.as_fd()];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(&rights))
        || sendmsg(
            io::stdin(),
            &[IoSlice::new(b"S")],
            &mut control,
            SendFlags::NOSIGNAL | SendFlags::DONTWAIT,
        )? != 1
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

// Only announce the slot after both writes complete. The desktop sends
// its next request after copying these pixels into an owned buffer.
pub(super) fn publish(file: &File, id: u64, frame: &RgbImage) -> io::Result<()> {
    let mut marker = [0; 16];
    marker[..8].copy_from_slice(&id.to_le_bytes());
    marker[8..12].copy_from_slice(&frame.width().to_le_bytes());
    marker[12..].copy_from_slice(&frame.height().to_le_bytes());
    file.write_all_at(frame.as_raw(), 16)?;
    file.write_all_at(&marker, 0)
}
