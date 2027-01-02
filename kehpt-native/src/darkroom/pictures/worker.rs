//! One project-scoped preview process. All pipe I/O, waiting and fallback
//! happen off the UI thread. An interrupted exchange retires both pipes.
mod shared;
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
            camera: None,
            gpu: None,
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
    pub(super) gpu: Option<gpu::Request>,
    // Owned by this single outstanding request. Never insert a provisional
    // camera image into the texture or histogram cache.
    camera: Option<(Context, Arc<std::sync::OnceLock<TextureHandle>>)>,
}

impl Ticket {
    pub(super) fn allow_camera(&mut self, ctx: &Context) {
        self.camera = Some((ctx.clone(), Default::default()));
    }

    pub(super) fn camera_preview(&self) -> Option<TextureHandle> {
        if !self.current() {
            return None;
        }
        self.camera.as_ref()?.1.get().cloned()
    }

    fn show_camera(&self, bytes: &[u8]) {
        if let (Some((ctx, slot)), Ok((size, rgb))) = (&self.camera, fit_frame(bytes, 800)) {
            if self.current() {
                let data = egui::ColorImage::from_rgb(size, rgb);
                let _ =
                    slot.set(ctx.load_texture("Quick preview", data, egui::TextureOptions::LINEAR));
                ctx.request_repaint();
            }
        }
    }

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
        let camera = self.camera.is_some() && size == Direct(1600);
        if camera {
            request["camera_preview"] = json!(true);
        }
        let upload = self.gpu.as_ref().map(|g| g.base);
        if let Some(token) = upload {
            request["gpu_base"] = json!(token);
        }
        let bytes = serde_json::to_vec(&request).ok()?;
        if bytes.len() > 16 << 20 {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let packet = Packet {
            id: self.id,
            edge,
            camera,
            upload,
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
                    Ok((3, pixels)) => {
                        self.show_camera(&pixels);
                        continue;
                    }
                    Ok((status, pixels)) => {
                        if trace::enabled() {
                            eprintln!(
                                "preview id={} launched={launch} resident={} bytes={} worker_us={}",
                                self.id,
                                matches!(status, 2 | 5),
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
    camera: bool,
    upload: Option<u64>,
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
        let (mut channel, writer) = shared::Channel::prepare(&mut command);
        let mut child = command
            .args(["project", "preview-worker", root])
            .stdout(Stdio::piped())
            .stderr(if started.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .spawn()?;
        let mut input = writer.unwrap_or_else(|| Box::new(child.stdin.take().unwrap()));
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
                    let Ok(result) = exchange(&mut channel, &packet, &mut input, &mut output)
                    else {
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
    channel: &mut shared::Channel,
    packet: &Packet,
    input: &mut impl Write,
    output: &mut impl Read,
) -> io::Result<(u8, Vec<u8>)> {
    input.write_all(&packet.id.to_le_bytes())?;
    input.write_all(&(packet.bytes.len() as u32).to_le_bytes())?;
    input.write_all(&packet.bytes)?;
    input.flush()?;
    let first = receive(channel, packet, output, packet.camera)?;
    if first.0 != 3 {
        return Ok(first);
    }
    packet
        .reply
        .send(first)
        .map_err(|_| io::ErrorKind::BrokenPipe)?;
    // Always drain the final reply, even if the user switched versions.
    receive(channel, packet, output, false)
}

fn receive(
    channel: &mut shared::Channel,
    packet: &Packet,
    output: &mut impl Read,
    allow_camera: bool,
) -> io::Result<(u8, Vec<u8>)> {
    let mut header = [0; 9];
    output.read_exact(&mut header)?;
    let status = header[8];
    if header[..8] != packet.id.to_le_bytes() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let Some(token) = packet.upload {
        match status {
            0 => return Ok((0, vec![])),
            5 if token != 0 => return Ok((5, vec![])),
            4 if packet.edge == 800 => return gpu::read_base(output).map(|bytes| (4, bytes)),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
    if status > 2 && !(allow_camera && status == 3) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if status == 0 {
        return Ok((0, vec![]));
    }
    let read = (status != 3 && trace::enabled()).then(Instant::now);
    let mut pixels = [0; 12];
    output.read_exact(&mut pixels)?;
    let w = u32::from_le_bytes(pixels[4..8].try_into().unwrap());
    let h = u32::from_le_bytes(pixels[8..12].try_into().unwrap());
    let limit = if status == 3 { 800 } else { 1600 };
    let in_slot = matches!(status, 1 | 2) && &pixels[..4] == b"KHM1";
    if (!in_slot && &pixels[..4] != b"KHP1") || w.min(h) == 0 || w.max(h) > packet.edge.min(limit) {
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
    if in_slot {
        channel.read(packet.id, &mut frame)?;
    } else {
        output.read_exact(&mut frame[12..])?;
    }
    if let Some(start) = read {
        eprintln!(
            "transfer id={} read_us={} reused={reused} shared={in_slot}",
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
    fn acknowledgements_require_an_uploaded_texture_and_matching_ticket() {
        let (tx, _) = mpsc::channel();
        let mut packet = Packet {
            id: 16,
            edge: 800,
            camera: false,
            upload: None,
            bytes: vec![],
            spare: Spare::default(),
            reply: tx,
        };
        let read = |packet: &Packet, id: u64, status: u8| {
            let mut response = id.to_le_bytes().to_vec();
            response.push(status);
            receive(
                &mut shared::Channel::default(),
                packet,
                &mut response.as_slice(),
                false,
            )
        };
        assert!(read(&packet, 16, 5).is_err());
        packet.upload = Some(0);
        assert!(read(&packet, 16, 5).is_err());
        packet.upload = Some(15);
        assert!(read(&packet, 15, 5).is_err());
        assert!(read(&packet, 16, 1).is_err());
        assert_eq!(read(&packet, 16, 5).unwrap(), (5, vec![]));
        assert_eq!(read(&packet, 16, 0).unwrap(), (0, vec![]));
    }

    #[test]
    fn only_one_requested_camera_frame_can_precede_the_matching_final_reply() {
        let (tx, rx) = mpsc::channel();
        let packet = Packet {
            id: 7,
            edge: 1600,
            camera: true,
            upload: None,
            bytes: vec![],
            spare: Spare::default(),
            reply: tx,
        };
        let frame = |id: u64, status, pixel| {
            let mut data = id.to_le_bytes().to_vec();
            data.push(status);
            data.extend_from_slice(b"KHP1");
            data.extend_from_slice(&1u32.to_le_bytes());
            data.extend_from_slice(&1u32.to_le_bytes());
            data.extend_from_slice(&[pixel; 3]);
            data
        };
        let read = |tail: Vec<u8>| {
            let mut data = frame(7, 3, 42);
            data.extend(tail);
            let result = exchange(
                &mut shared::Channel::default(),
                &packet,
                &mut vec![],
                &mut data.as_slice(),
            );
            assert_eq!(rx.try_recv().unwrap(), (3, frame(7, 3, 42)[9..].to_vec()));
            result
        };
        assert_eq!(
            read(frame(7, 1, 86)).unwrap(),
            (1, frame(7, 1, 86)[9..].to_vec())
        );
        assert!(read(frame(7, 3, 96)).is_err());
        assert!(read(frame(9, 1, 86)).is_err());
        assert!(read(vec![]).is_err());
        assert_eq!(
            read([7u64.to_le_bytes().as_slice(), &[0]].concat()).unwrap(),
            (0, vec![])
        );
        let mut too_wide = frame(7, 3, 42);
        too_wide[13..17].copy_from_slice(&801u32.to_le_bytes());
        assert_eq!(
            exchange(
                &mut shared::Channel::default(),
                &packet,
                &mut vec![],
                &mut too_wide.as_slice()
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::InvalidData
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn provisional_photo_is_only_visible_in_the_waiting_loupe_and_has_no_readings() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let mut ticket = cache.worker.ticket();
        ticket.allow_camera(&ctx);
        ticket.show_camera(b"KHP1\x01\0\0\0\x01\0\0\0abc");
        let texture = ticket.camera_preview().unwrap().id();
        let row = json!({"path":"photo.dng","settings":{"linear":{}}});
        let key = (0, Direct(1600), row["settings"].to_string(), None);
        let (tx, rx) = mpsc::channel();
        cache.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: key.clone(),
            ticket: Some(ticket.clone()),
            rx,
        });
        let draw = |cache: &mut Cache, placement| {
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(ui.min_rect().min, vec2(360., 240.));
                    assert!(cache
                        .image(ui, "", 0, &row, rect, placement, false, None)
                        .is_none());
                });
            });
            ctx.tessellate(output.shapes,output.pixels_per_point).iter().any(|p|
                matches!(&p.primitive, egui::epaint::Primitive::Mesh(m) if m.texture_id == texture))
        };
        let loupe = Placement::Loupe {
            developing: true,
            clipping: false,
        };
        assert!(draw(&mut cache, loupe));
        assert!(!draw(
            &mut cache,
            Placement::Loupe {
                developing: true,
                clipping: true
            }
        ));
        assert!(!draw(&mut cache, Placement::Variation));
        assert!(cache.ready.is_empty() && cache.order.is_empty());
        assert!(cache
            .camera_preview(&(1, Direct(1600), key.2.clone(), None))
            .is_none());
        assert!(cache
            .camera_preview(&(0, Direct(1600), "{}".into(), None))
            .is_none());
        cache.worker.switch_copy();
        assert!(!draw(&mut cache, loupe));
        assert!(ticket.camera_preview().is_none());
        drop(tx);
    }

    #[test]
    fn reject_stale_truncated_and_oversized_responses_before_upload() {
        let (tx, _) = mpsc::channel();
        let packet = Packet {
            id: 7,
            edge: 1600,
            camera: false,
            upload: None,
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
        let read = |mut data: &[u8]| {
            exchange(
                &mut shared::Channel::default(),
                &packet,
                &mut vec![],
                &mut data,
            )
        };
        assert_eq!(read(&response).unwrap(), (2, response[9..].to_vec()));
        let mut unnegotiated = response.clone();
        unnegotiated[9..13].copy_from_slice(b"KHM1");
        assert!(read(&unnegotiated).is_err());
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
            camera: false,
            upload: None,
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
            exchange(
                &mut shared::Channel::default(),
                &packet,
                &mut Vec::new(),
                &mut reply.as_slice(),
            )
            .map(|(_, frame)| frame)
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
        let command = || {
            let mut cmd = Command::new(&engine);
            cmd.env("HOME", dir.path()).env("USERPROFILE", dir.path());
            cmd
        };
        let open = || {
            let result = command()
                .args(["project", "open"])
                .arg(&root)
                .output()
                .unwrap();
            assert!(result.status.success());
            let row = serde_json::from_slice::<Value>(&result.stdout).unwrap()["photos"][0].clone();
            assert!(row["stamp"].is_array());
            row
        };
        let mut base = open();
        base["settings"] = json!({"linear":{},"exposure":0.3});
        let mut updated = base.clone();
        updated["settings"]["exposure"] = json!(1.);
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

        // A real replacement at the same path must invalidate the resident
        // base, even for an identical edit. Never retry a rejected original.
        let path = root.join("a.jpg");
        let original = std::fs::read(&path).unwrap();
        image::RgbImage::from_pixel(224, 144, image::Rgb([12, 220, 80]))
            .save(&path)
            .unwrap();
        assert_ne!(original.len(), std::fs::read(&path).unwrap().len());
        assert!(request(&mut session, &updated).unwrap().is_err());
        assert_eq!(fallbacks.get(), 0);

        // Restore the original bytes and reopen for a fresh stamp before
        // interrupting the worker. Carry only the still-unsaved adjustment.
        std::fs::write(&path, &original).unwrap();
        let mut restored = open();
        restored["settings"] = updated["settings"].clone();
        assert_eq!(request(&mut session, &restored).unwrap().unwrap(), second);
        session
            .pipe
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .child
            .kill()
            .unwrap();
        assert_eq!(request(&mut session, &restored).unwrap().unwrap(), second);
        assert_eq!(fallbacks.get(), 1);
        assert_eq!(request(&mut session, &restored).unwrap().unwrap(), second);
        assert_eq!(fallbacks.get(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert!(!root.join("a.jpg.kehpt.json").exists());
    }
}
