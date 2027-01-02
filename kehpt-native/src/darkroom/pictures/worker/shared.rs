//! Optional transport for final RGB frames. Each worker owns one slot.
//! The serial I/O thread finishes the copy before sending another request.
#[cfg(target_os = "linux")]
use std::{
    fs::File,
    os::unix::{fs::FileExt, net::UnixStream},
};
use std::{
    io::{self, Write},
    process::{Command, Stdio},
};

#[derive(Default)]
pub(super) struct Channel {
    #[cfg(target_os = "linux")]
    socket: Option<UnixStream>,
    #[cfg(target_os = "linux")]
    file: Option<File>,
}

impl Channel {
    pub(super) fn prepare(command: &mut Command) -> (Self, Option<Box<dyn Write + Send>>) {
        command
            .stdin(Stdio::piped())
            .env_remove("KEHPT_PREVIEW_CHANNEL_V1");
        #[cfg(target_os = "linux")]
        if std::env::var_os("KEHPT_SHARED_PREVIEW").as_deref() == Some(std::ffi::OsStr::new("1")) {
            if let Ok((channel, writer)) = Self::pair(command) {
                return (channel, Some(Box::new(writer)));
            }
        }
        (Self::default(), None)
    }

    #[cfg(target_os = "linux")]
    fn pair(command: &mut Command) -> io::Result<(Self, UnixStream)> {
        use std::os::fd::OwnedFd;
        let (parent, child) = UnixStream::pair()?;
        let socket = Some(parent.try_clone()?);
        command
            .stdin(Stdio::from(OwnedFd::from(child)))
            .env("KEHPT_PREVIEW_CHANNEL_V1", "1");
        Ok((Self { socket, file: None }, parent))
    }

    // A slot reply on stdout is only sent after the descriptor is queued
    // on stdin. Never block on a missing or malformed descriptor.
    #[cfg(target_os = "linux")]
    fn accept(socket: &UnixStream) -> io::Result<File> {
        use rustix::{
            fs::{fcntl_get_seals, SealFlags},
            net::{recvmsg, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags},
        };
        use std::{io::IoSliceMut, mem::MaybeUninit};
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let mut tag = [0];
        let got = recvmsg(
            socket,
            &mut [IoSliceMut::new(&mut tag)],
            &mut control,
            RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC,
        )?;
        if got.bytes != 1 || tag != *b"S" || got.flags.contains(ReturnFlags::CTRUNC) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut messages = control.drain();
        let Some(RecvAncillaryMessage::ScmRights(mut rights)) = messages.next() else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let file = File::from(rights.next().ok_or(io::ErrorKind::InvalidData)?);
        if rights.next().is_some()
            || messages.next().is_some()
            || !fcntl_get_seals(&file)?
                .contains(SealFlags::SHRINK | SealFlags::GROW | SealFlags::SEAL)
            || file.metadata()?.len() != kehpt_render::PREVIEW_SLOT_BYTES
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(file)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn read(&mut self, id: u64, frame: &mut [u8]) -> io::Result<()> {
        if self.file.is_none() {
            let socket = self.socket.take().ok_or(io::ErrorKind::InvalidData)?;
            self.file = Some(Self::accept(&socket)?);
        }
        let file = self.file.as_ref().ok_or(io::ErrorKind::InvalidData)?;
        let mut marker = [0; 16];
        file.read_exact_at(&mut marker, 0)?;
        if marker[..8] != id.to_le_bytes() || marker[8..] != frame[4..12] {
            return Err(io::ErrorKind::InvalidData.into());
        }
        file.read_exact_at(&mut frame[12..], 16)?;
        frame[..4].copy_from_slice(b"KHP1");
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn read(&mut self, _: u64, _: &mut [u8]) -> io::Result<()> {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn missing_handle_does_not_wait_for_another_message() {
        let (parent, mut child) = UnixStream::pair().unwrap();
        assert_eq!(
            Channel::accept(&parent).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        child.write_all(b"S").unwrap();
        assert_eq!(
            Channel::accept(&parent).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn stale_ticket_or_dimensions_cannot_replace_the_current_frame() {
        let file = tempfile::tempfile().unwrap();
        file.write_all_at(b"\x07\0\0\0\0\0\0\0\x01\0\0\0\x01\0\0\0abc", 0)
            .unwrap();
        let mut channel = Channel {
            file: Some(file),
            socket: None,
        };
        let mut frame = *b"KHM1\x01\0\0\0\x01\0\0\0xyz";
        assert!(channel.read(8, &mut frame).is_err());
        frame[4] = 2;
        assert!(channel.read(7, &mut frame).is_err());
        assert_eq!(&frame[12..], b"xyz");
        frame[4] = 1;
        channel.read(7, &mut frame).unwrap();
        assert_eq!(&frame, b"KHP1\x01\0\0\0\x01\0\0\0abc");
    }

    #[test]
    #[ignore = "requires KEHPT_TEST_PREVIEW_ENGINE and Linux descriptor passing"]
    fn compare_shared_and_inline_previews() {
        use super::super::{exchange, Packet, Spare};
        use std::{sync::mpsc, time::Instant};

        let engine = std::env::var_os("KEHPT_TEST_PREVIEW_ENGINE").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Project");
        std::fs::create_dir(&root).unwrap();
        image::RgbImage::from_fn(1600, 1600, |x, y| {
            image::Rgb([x as u8, y as u8, (x + y) as u8])
        })
        .save(root.join("frame.jpg"))
        .unwrap();
        let start = |shared: bool| {
            let mut command = Command::new(&engine);
            command
                .args(["project", "preview-worker"])
                .arg(&root)
                .env("HOME", dir.path())
                .env_remove("KEHPT_PREVIEW_TRACE")
                .env("KEHPT_PREVIEW_CHANNEL_V1", "1")
                .stdout(Stdio::piped());
            // Force the same offer on a pipe to check inline fallback.
            let (mut channel, writer) = if shared {
                let (channel, writer) = Channel::pair(&mut command).unwrap();
                (channel, Some(Box::new(writer) as Box<dyn Write + Send>))
            } else {
                command.stdin(Stdio::piped());
                (Channel::default(), None)
            };
            let mut child = command.spawn().unwrap();
            let mut input = writer.unwrap_or_else(|| Box::new(child.stdin.take().unwrap()));
            let mut output = child.stdout.take().unwrap();
            let spare = Spare::default();
            let render = move |id: u64, edge: u32| {
                let request = serde_json::json!({
                    "row": {"path":"frame.jpg","settings":{"exposure":id as f32 / 100.0}},
                    "edge": edge,
                    "interactive": edge == 800
                });
                let packet = Packet {
                    id,
                    edge,
                    camera: false,
                    upload: None,
                    bytes: request.to_string().into_bytes(),
                    spare: spare.clone(),
                    reply: mpsc::channel().0,
                };
                let start = Instant::now();
                let (status, frame) =
                    exchange(&mut channel, &packet, &mut input, &mut output).unwrap();
                let elapsed = start.elapsed().as_micros();
                assert_eq!(frame.len(), (12 + 3 * edge * edge) as usize);
                assert_eq!(channel.file.is_some(), shared);
                assert_eq!(status, if id == 1 { 1 } else { 2 });
                *spare.lock().unwrap() = frame;
                (spare.clone(), elapsed)
            };
            (child, render)
        };
        let (mut pipe_child, mut inline) = start(false);
        let (mut slot_child, mut slot) = start(true);
        let samples = if cfg!(debug_assertions) { 3 } else { 31 };
        let mut id = 0;
        for edge in [1600, 800] {
            let mut times = [vec![], vec![]];
            for iteration in 0..=samples {
                id += 1;
                let ((a, pipe_us), (b, slot_us)) = if id % 2 == 0 {
                    (inline(id, edge), slot(id, edge))
                } else {
                    let first = slot(id, edge);
                    (inline(id, edge), first)
                };
                assert!(
                    a.lock().unwrap().as_slice() == b.lock().unwrap().as_slice(),
                    "different pixels at edge {edge} ticket {id}"
                );
                if iteration > 0 {
                    times[0].push(pipe_us);
                    times[1].push(slot_us);
                }
            }
            for (index, mut samples) in times.into_iter().enumerate() {
                samples.sort_unstable();
                eprintln!(
                    "edge={edge} shared={} n={} worker_median_us={} worker_p95_us={}",
                    index == 1,
                    samples.len(),
                    samples[samples.len() / 2],
                    samples[(95 * samples.len()).div_ceil(100) - 1]
                );
            }
        }
        drop((inline, slot));
        assert!(pipe_child.wait().unwrap().success());
        assert!(slot_child.wait().unwrap().success());
    }
}
