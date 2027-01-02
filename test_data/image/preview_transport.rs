//! Standalone Linux timing experiment. Run with rustc as described in the
//! release checklist. Keep this single-threaded and outside the app and
//! Cargo test harness. All frames are synthetic.
//! All three modes reuse owned buffers at both ends of the transport.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("This experiment uses the Linux x86-64 mmap and fork ABI.");

use std::{
    ffi::c_void,
    io::{pipe, Read, Write},
    os::fd::AsRawFd,
    time::Instant,
};

const READ_WRITE: i32 = 1 | 2;
const SHARED_ANONYMOUS: i32 = 1 | 0x20;
const F_SETPIPE_SZ: i32 = 1031;
const F_GETPIPE_SZ: i32 = 1032;
const WARMUP: u64 = 10;
const SAMPLES: u64 = 100;

unsafe extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn munmap(addr: *mut u8, len: usize) -> i32;
    fn fcntl(fd: i32, op: i32, ...) -> i32;
    fn fork() -> i32;
    fn waitpid(pid: i32, status: *mut i32, opts: i32) -> i32;
    fn _exit(status: i32) -> !;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Transport {
    Pipe,
    LargePipe,
    Shared,
}

fn trial(w: u32, h: u32, transport: Transport) {
    let shared = transport == Transport::Shared;
    let n = 3 * (w * h) as usize;
    // SAFETY: fixed, nonzero test sizes. The kernel chooses a new mapping.
    // Check MAP_FAILED before use, and keep the region until the child exits.
    let slot = unsafe { mmap(std::ptr::null_mut(), n, READ_WRITE, SHARED_ANONYMOUS, -1, 0) };
    assert_ne!(slot as usize, usize::MAX);
    assert!(!slot.is_null());
    let (mut req, mut send) = pipe().unwrap();
    let (mut take, mut out) = pipe().unwrap();
    // SAFETY: out is a live pipe descriptor. The size command takes an
    // integer argument. Some systems disallow increasing the buffer.
    let capacity = unsafe {
        if transport == Transport::LargePipe {
            fcntl(out.as_raw_fd(), F_SETPIPE_SZ, 1_i32 << 20);
        }
        fcntl(out.as_raw_fd(), F_GETPIPE_SZ)
    };
    assert!(capacity > 0);
    // SAFETY: this executable has a single thread and no background tasks.
    // The child owns its pair of pipe ends and exits without running main again.
    let pid = unsafe { fork() };
    assert!(pid >= 0);
    if pid == 0 {
        drop(take);
        drop(send);
        let mut frame = vec![0; n];
        for (i, b) in frame.iter_mut().enumerate() {
            *b = (i * 13 + 32) as u8;
        }
        let mut packet = [0u8; 268];
        while req.read_exact(&mut packet).is_ok() {
            let mut reply = [0; 21];
            reply[..8].copy_from_slice(&packet[..8]);
            reply[8] = 2;
            reply[9..13].copy_from_slice(b"KHP1");
            reply[13..17].copy_from_slice(&w.to_le_bytes());
            reply[17..].copy_from_slice(&h.to_le_bytes());
            frame[0] = packet[0];
            frame[n - 1] = packet[0] ^ 255;
            // SAFETY: the child is the only writer. Both buffers hold n
            // bytes without overlap. The parent only reads after this reply
            // and finishes copying before sending another request.
            if shared {
                unsafe { std::ptr::copy_nonoverlapping(frame.as_ptr(), slot, n) }
            }
            out.write_all(&reply).unwrap();
            if !shared {
                out.write_all(&frame).unwrap();
            }
        }
        // SAFETY: the child has no buffered output to flush.
        unsafe { _exit(0) }
    }
    drop(out);
    drop(req);
    let mut bytes = vec![0; n];
    let mut expected: Vec<u8> = (0..n).map(|i| (i * 13 + 32) as u8).collect();
    let mut times = Vec::new();
    for id in 0..WARMUP + SAMPLES {
        let mut packet = [0u8; 268];
        packet[..8].copy_from_slice(&id.to_le_bytes());
        packet[8..12].copy_from_slice(&256u32.to_le_bytes());
        let mut reply = [0u8; 21];
        let start = Instant::now();
        send.write_all(&packet[..8]).unwrap();
        send.write_all(&packet[8..12]).unwrap();
        send.write_all(&packet[12..]).unwrap();
        take.read_exact(&mut reply[..9]).unwrap();
        take.read_exact(&mut reply[9..]).unwrap();
        // SAFETY: the complete header transfers ownership until the next
        // request. The slot and the parent's reusable buffer are disjoint
        // and both contain n bytes.
        if shared {
            unsafe { std::ptr::copy_nonoverlapping(slot, bytes.as_mut_ptr(), n) }
        } else {
            take.read_exact(&mut bytes).unwrap();
        }
        let micros = start.elapsed().as_micros();
        assert_eq!(reply[..8], packet[..8]);
        assert_eq!(&reply[9..13], b"KHP1");
        assert_eq!(reply[8], 2);
        assert_eq!(reply[13..17], w.to_le_bytes());
        assert_eq!(reply[17..21], h.to_le_bytes());
        expected[0] = id as u8;
        expected[n - 1] = id as u8 ^ 255;
        assert!(bytes == expected);
        if id >= WARMUP {
            times.push(micros)
        }
    }
    drop(send);
    let mut status = 0;
    // SAFETY: wait for our child and pass a writable status word. After
    // it exits no reader or writer has access to this mapping.
    assert_eq!(unsafe { waitpid(pid, &mut status, 0) }, pid);
    assert_eq!(status, 0);
    assert_eq!(unsafe { munmap(slot, n) }, 0);
    times.sort_unstable();
    let mid = times.len() / 2;
    println!(
        "{}x{} {transport:?} capacity={capacity} bytes={} median_us={} p95_us={}",
        w,
        h,
        n,
        (times[mid - 1] + times[mid]) / 2,
        times[(times.len() * 95).div_ceil(100) - 1]
    );
}

fn main() {
    use Transport::*;
    for (w, h) in [(800, 600), (1600, 1200), (1600, 1600)] {
        for transport in [Pipe, LargePipe, Shared, Shared, LargePipe, Pipe] {
            trial(w, h, transport);
        }
    }
}
