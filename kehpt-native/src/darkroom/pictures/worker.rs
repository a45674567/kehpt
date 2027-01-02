//! One project-scoped preview process. All pipe I/O, waiting and fallback
//! happen off the UI thread. An interrupted exchange retires both pipes.
use super::*;
use std::{
    io::{self, Read},
    process::{Child, Command},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

// Changing a virtual copy invalidates the visible result. Changing the
// original also interrupts the in-flight decode and retires its pipes.
#[derive(Default)]
struct Generation {
    selection: AtomicU64,
    source: AtomicU64,
}

// Only completed measurement jobs give a buffer back. Keep at most one
// idle allocation per session, bounded by the largest accepted RGB reply.
type Spare = Arc<Mutex<Vec<u8>>>;
const MAX_FRAME_BYTES: usize = 12 + 3 * 1600 * 1600;

#[derive(Default)]
pub(super) struct Session {
    pipe: Arc<Mutex<Option<Pipe>>>,
    generation: Arc<Generation>,
    spare: Spare,
    next: u64,
}

impl Session {
    pub(super) fn cancel(&self) {
        // Invalidate delivery before breaking the receive loop. An interrupted
        // exchange must never trigger a CLI retry for the old selection.
        self.switch_copy();
        self.generation.source.fetch_add(1, Ordering::Release);
    }

    pub(super) fn switch_copy(&self) {
        self.generation.selection.fetch_add(1, Ordering::Release);
    }

    pub(super) fn ticket(&mut self) -> Ticket {
        self.next = self.next.wrapping_add(1);
        Ticket {
            pipe: self.pipe.clone(),
            generation: self.generation.clone(),
            spare: self.spare.clone(),
            selection: self.generation.selection.load(Ordering::Acquire),
            source: self.generation.source.load(Ordering::Acquire),
            id: self.next,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Clone)]
pub(super) struct Ticket {
    pipe: Arc<Mutex<Option<Pipe>>>,
    generation: Arc<Generation>,
    spare: Spare,
    selection: u64,
    source: u64,
    pub(super) id: u64,
}

impl Ticket {
    pub(super) fn current(&self) -> bool {
        self.generation.selection.load(Ordering::Acquire) == self.selection
    }

    pub(super) fn recycle(&self, pixels: Vec<u8>) {
        if pixels.capacity() <= MAX_FRAME_BYTES && self.same_source() {
            if let Ok(mut slot) = self.spare.try_lock() {
                if slot.capacity() < pixels.capacity() {
                    *slot = pixels;
                }
            }
        }
    }

    fn same_source(&self) -> bool {
        self.generation.source.load(Ordering::Acquire) == self.source
    }

    fn request(
        &self,
        root: &str,
        size: Size,
        row: &Value,
        command: impl FnOnce() -> io::Result<Command>,
    ) -> Option<Result<Vec<u8>, String>> {
        let mut session = self.pipe.lock().ok()?;
        if !self.current() {
            return None;
        }
        let start = Instant::now();
        let launch = session.as_ref().is_none_or(|p| p.root != root);
        if launch {
            *session = None;
            *session = Some(Pipe::spawn(command().ok()?, root, self.id).ok()?);
        }
        let edge = size.edge();
        let mut request = json!({"row":row,"edge":edge});
        if size.draft() {
            request["interactive"] = json!(true);
        }
        let bytes = serde_json::to_vec(&request).ok()?;
        if bytes.len() > 16 << 20 {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let packet = Packet {
            id: self.id,
            edge,
            bytes,
            spare: self.spare.clone(),
            reply: tx,
        };
        if session.as_ref()?.requests.send(packet).is_ok() {
            // Once sent, drain the bounded response across compatible version
            // changes. The next version reuses the base. render() still drops
            // the old frame before it can trigger fallback or texture upload.
            while self.same_source() && start.elapsed() < kehpt_render::PREVIEW_REQUEST_TIMEOUT {
                match rx.recv_timeout(Duration::from_millis(40)) {
                    Ok((status, pixels)) => {
                        if trace::enabled() {
                            eprintln!(
                                "preview id={} launched={launch} resident={} bytes={} worker_us={}",
                                self.id,
                                status == 2,
                                pixels.len(),
                                start.elapsed().as_micros()
                            );
                        }
                        return Some(if status == 0 {
                            Err(
                                "Preview unavailable. Check the original and reopen the folder."
                                    .into(),
                            )
                        } else {
                            Ok(pixels)
                        });
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                }
            }
        }
        *session = None;
        None
    }
}

// A transport failure retries the same edit once. Explicit rejections
// (including changed sources) and obsolete selections never retry.
pub(super) fn render(
    ticket: Option<&Ticket>,
    root: &str,
    size: Size,
    row: &Value,
    command: impl FnOnce() -> io::Result<Command>,
    fallback: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Option<Result<Vec<u8>, String>> {
    let response = ticket.and_then(|t| t.request(root, size, row, command));
    if ticket.is_some_and(|t| !t.current()) {
        return None;
    }
    Some(response.unwrap_or_else(fallback))
}

struct Packet {
    id: u64,
    edge: u32,
    bytes: Vec<u8>,
    spare: Spare,
    reply: mpsc::Sender<(u8, Vec<u8>)>,
}

struct Pipe {
    root: String,
    child: Child,
    requests: mpsc::Sender<Packet>,
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Pipe {
    fn spawn(mut command: Command, root: &str, first: u64) -> io::Result<Self> {
        let started = trace::enabled().then(Instant::now);
        let mut child = command
            .args(["project", "preview-worker", root])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if started.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (requests, rx) = mpsc::channel::<Packet>();
        let diagnostic = child.stderr.take();
        let pipe = Self {
            root: root.to_owned(),
            child,
            requests,
        };
        if let (Some(stderr), Some(start)) = (diagnostic, started) {
            std::thread::Builder::new()
                .name("preview timing".into())
                .spawn(move || trace::engine::drain(stderr, start, first))?;
        }
        std::thread::Builder::new()
            .name("preview pipe".into())
            .spawn(move || {
                while let Ok(packet) = rx.recv() {
                    let Ok(result) = exchange(&packet, &mut input, &mut output) else {
                        break;
                    };
                    if packet.reply.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(pipe)
    }
}

fn exchange(
    packet: &Packet,
    input: &mut impl Write,
    output: &mut impl Read,
) -> io::Result<(u8, Vec<u8>)> {
    input.write_all(&packet.id.to_le_bytes())?;
    input.write_all(&(packet.bytes.len() as u32).to_le_bytes())?;
    input.write_all(&packet.bytes)?;
    input.flush()?;
    let mut header = [0; 9];
    output.read_exact(&mut header)?;
    let status = header[8];
    if header[..8] != packet.id.to_le_bytes() || status > 2 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if status == 0 {
        return Ok((0, vec![]));
    }
    let read = trace::enabled().then(Instant::now);
    let mut pixels = [0; 12];
    output.read_exact(&mut pixels)?;
    let w = u32::from_le_bytes(pixels[4..8].try_into().unwrap());
    let h = u32::from_le_bytes(pixels[8..12].try_into().unwrap());
    if &pixels[..4] != b"KHP1" || w.min(h) == 0 || w.max(h) > packet.edge.min(1600) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let size = (12 + 3 * w * h) as usize;
    let mut frame = packet
        .spare
        .try_lock()
        .map(|mut slot| std::mem::take(&mut *slot))
        .unwrap_or_default();
    let reused = frame.capacity() >= size;
    if reused {
        frame.resize(size, 0);
    } else {
        frame = vec![0; size];
    }
    frame[..12].copy_from_slice(&pixels);
    // A short read always drops the entire buffer, including its old contents.
    output.read_exact(&mut frame[12..])?;
    if let Some(start) = read {
        eprintln!(
            "transfer id={} read_us={} reused={reused}",
            packet.id,
            start.elapsed().as_micros()
        );
    }
    Ok((status, frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_stale_truncated_and_oversized_responses_before_upload() {
        let (tx, _) = mpsc::channel();
        let packet = Packet {
            id: 7,
            edge: 1600,
            bytes: b"{}".to_vec(),
            spare: Spare::default(),
            reply: tx,
        };
        let mut response = 7u64.to_le_bytes().to_vec();
        response.push(2);
        response.extend_from_slice(b"KHP1");
        response.extend_from_slice(&1u32.to_le_bytes());
        response.extend_from_slice(&1u32.to_le_bytes());
        response.extend_from_slice(&[10, 20, 30]);
        let read = |mut data: &[u8]| exchange(&packet, &mut vec![], &mut data);
        assert_eq!(read(&response).unwrap(), (2, response[9..].to_vec()));
        for len in 0..response.len() {
            assert!(read(&response[..len]).is_err());
        }
        for (index, value) in [(0, 8), (8, 3), (9, 0), (13, 0), (16, 1)] {
            let mut data = response.clone();
            data[index] = value;
            assert!(read(&data).is_err());
        }
    }

    #[test]
    fn completed_frames_share_one_bounded_spare_without_replaying_old_pixels() {
        let mut session = Session::default();
        let ticket = session.ticket();
        let (tx, _) = mpsc::channel();
        let packet = Packet {
            id: ticket.id,
            edge: 1600,
            bytes: b"{}".to_vec(),
            spare: session.spare.clone(),
            reply: tx,
        };
        let read = |width: u32, rgb: &[u8]| {
            let mut reply = packet.id.to_le_bytes().to_vec();
            reply.extend_from_slice(b"\x02KHP1");
            reply.extend_from_slice(&width.to_le_bytes());
            reply.extend_from_slice(&1u32.to_le_bytes());
            reply.extend_from_slice(rgb);
            exchange(&packet, &mut Vec::new(), &mut reply.as_slice()).map(|(_, frame)| frame)
        };
        let first = read(2, &[1; 6]).unwrap();
        let addr = first.as_ptr();
        ticket.recycle(first);
        let second = read(1, &[2; 3]).unwrap();
        assert_eq!(second.as_ptr(), addr);
        assert_eq!(fit_frame(&second, 1600).unwrap(), ([1, 1], &[2; 3][..]));
        // The second frame is still in use. An overlapping read needs its own storage.
        let third = read(1, &[3; 3]).unwrap();
        assert_ne!(third.as_ptr(), addr);
        assert_eq!(&second[12..], &[2; 3]);
        ticket.recycle(second);
        ticket.recycle(third);
        let fourth = read(2, &[4; 6]).unwrap();
        assert_eq!(fourth.as_ptr(), addr);
        assert_eq!(&fourth[12..], &[4; 6]);
        ticket.recycle(fourth);
        assert!(read(2, &[5; 5]).is_err());
        assert_eq!(session.spare.lock().unwrap().capacity(), 0);
        ticket.recycle(Vec::with_capacity(MAX_FRAME_BYTES + 1));
        assert_eq!(session.spare.lock().unwrap().capacity(), 0);
        session.cancel();
        ticket.recycle(vec![6; 24]);
        assert_eq!(session.spare.lock().unwrap().capacity(), 0);
    }

    #[test]
    fn selections_and_closed_projects_invalidate_pending_requests() {
        let mut session = Session::default();
        let pending = session.ticket();
        session.cancel();
        assert!(!pending.current());
        assert!(pending
            .request("unused", Direct(1600), &Value::Null, || panic!(
                "late launch"
            ))
            .is_none());
        let next = session.ticket();
        assert!(next.current());
        drop(session);
        assert!(!next.current());
    }

    #[test]
    fn only_compatible_versions_allow_a_pending_render_to_finish() {
        let first = json!({"path":"a.dng","stamp":[100,18],"source":"original",
            "settings":{"linear":{},"exposure":1.}});
        let mut copy = first.clone();
        copy["settings"]["exposure"] = json!(-1.);
        copy["settings"]["linear"]["warmth"] = json!(10);
        let check = |other: Value, finish: bool| {
            let mut room = Room {
                photos: vec![first.clone(), other],
                ..Default::default()
            };
            let old = room.pictures.worker.ticket();
            room.select(1);
            assert!(!old.current());
            assert_eq!(old.same_source(), finish);
        };
        check(copy.clone(), true);
        for (field, value) in [
            ("path", json!("b.dng")),
            ("stamp", json!([100, 19])),
            ("stamp", Value::Null),
            ("source", json!("replaced")),
            ("settings", json!({})),
            ("settings", json!({"exposure":1.})),
            ("settings", json!({"linear":{"negative":{"enabled":true}}})),
        ] {
            let mut changed = copy.clone();
            changed[field] = value;
            check(changed, false);
        }
    }

    #[test]
    fn superseded_versions_cannot_launch_and_later_photo_changes_abort_the_drain() {
        let mut session = Session::default();
        let first = session.ticket();
        session.switch_copy();
        assert!(first.same_source());
        assert!(!first.current());
        assert!(render(
            Some(&first),
            "",
            Direct(1600),
            &Value::Null,
            || panic!("obsolete launch"),
            || panic!("obsolete retry")
        )
        .is_none());
        let second = session.ticket();
        session.cancel();
        assert!(!first.same_source());
        assert!(!second.same_source());
        assert!(!second.current());
    }

    #[test]
    #[ignore = "requires KEHPT_TEST_PREVIEW_ENGINE"]
    fn switching_copies_during_launch_reuses_the_decoded_base_without_publishing_old_edits() {
        let engine = std::env::var_os("KEHPT_TEST_PREVIEW_ENGINE").unwrap();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let root = dir.join("Project");
        std::fs::create_dir(&root).unwrap();
        image::RgbImage::from_pixel(120, 80, image::Rgb([60, 90, 70]))
            .save(root.join("frame.jpg"))
            .unwrap();
        let path = root.to_str().unwrap();
        let mut session = Session::default();
        let old = session.ticket();
        let row =
            json!({"path":"frame.jpg", "id":"original","settings":{"linear":{},"exposure":-1.0}});
        let result = render(
            Some(&old),
            path,
            Direct(1600),
            &row,
            || {
                // Change selection inside launch rather than racing an arbitrary sleep.
                session.switch_copy();
                let mut cmd = Command::new(&engine);
                cmd.env("HOME", dir).env("USERPROFILE", dir);
                Ok(cmd)
            },
            || panic!("superseded fallback"),
        );
        assert!(result.is_none());
        assert!(session.pipe.lock().unwrap().is_some());
        let disk = dir.join(".kehpt/linear-previews");
        std::fs::rename(&disk, dir.join("first-decode")).unwrap();
        let mut copy = row.clone();
        copy["settings"]["exposure"] = json!(1.);
        copy["id"] = json!("second");
        let next = |session: &mut Session, edit: &Value| {
            render(
                Some(&session.ticket()),
                path,
                Direct(1600),
                edit,
                || panic!("second launch"),
                || panic!("second decode"),
            )
            .unwrap()
            .unwrap()
        };
        let bright = next(&mut session, &copy);
        let dark = next(&mut session, &row);
        assert!(bright[12] > dark[12]);
        assert!(!disk.exists());
        assert!(!root.join("frame.jpg.kehpt.json").exists());
    }

    #[test]
    #[ignore = "set KEHPT_TEST_PREVIEW_ENGINE to an absolute path to the built kehpt executable"]
    fn real_session_recovers_from_worker_exit_and_keeps_unsaved_edits() {
        let engine = std::env::var_os("KEHPT_TEST_PREVIEW_ENGINE").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Project");
        std::fs::create_dir(&root).unwrap();
        image::RgbImage::from_pixel(128, 96, image::Rgb([80, 64, 72]))
            .save(root.join("a.jpg"))
            .unwrap();
        let mut session = Session::default();
        let base = json!({"path":"a.jpg","settings":{"linear":{},"exposure":0.3}});
        let mut updated = base.clone();
        updated["settings"]["exposure"] = json!(1.);
        let command = || {
            let mut cmd = Command::new(&engine);
            cmd.env("HOME", dir.path()).env("USERPROFILE", dir.path());
            cmd
        };
        let fallbacks = std::cell::Cell::new(0);
        let request = |session: &mut Session, row: &Value| {
            let ticket = session.ticket();
            render(
                Some(&ticket),
                root.to_str().unwrap(),
                Direct(1600),
                row,
                || Ok(command()),
                || {
                    fallbacks.set(fallbacks.get() + 1);
                    let mut input = tempfile::tempfile().unwrap();
                    serde_json::to_writer(&mut input, row).unwrap();
                    input.rewind().unwrap();
                    let output = command()
                        .args(["project", "detail"])
                        .arg(&root)
                        .args(["--edge", "1600"])
                        .stdin(input)
                        .output()
                        .unwrap();
                    assert!(
                        output.status.success(),
                        "{}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                    Ok(output.stdout)
                },
            )
        };
        let first = request(&mut session, &base).unwrap().unwrap();
        let second = request(&mut session, &updated).unwrap().unwrap();
        assert_ne!(first, second);
        let mut stale = updated.clone();
        stale["source"] = json!("0".repeat(64));
        assert!(request(&mut session, &stale).unwrap().is_err());
        assert_eq!(fallbacks.get(), 0);
        session
            .pipe
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .child
            .kill()
            .unwrap();
        assert_eq!(request(&mut session, &updated).unwrap().unwrap(), second);
        assert_eq!(fallbacks.get(), 1);
        assert_eq!(request(&mut session, &updated).unwrap().unwrap(), second);
        assert_eq!(fallbacks.get(), 1);
        assert!(!root.join("a.jpg.kehpt.json").exists());
    }
}
