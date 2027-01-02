//! The decoder may also write to stderr. Forward only the typed counters
//! emitted by the worker, never arbitrary decoder diagnostics or paths.
use std::io::{BufRead, BufReader, Read};
use std::time::Instant;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Stages {
    id: u64,
    verify_us: u64,
    lookup_us: u64,
    disk_hit: bool,
    decoded: bool,
    decode_us: u64,
    resize_us: u64,
    store_us: u64,
    prepare_us: u64,
    draft_us: u64,
    vector_pixels: Option<usize>,
    adjust_us: u64,
    send_us: u64,
}

pub(in crate::darkroom::pictures) fn drain(input: impl Read, started: Instant, first: u64) {
    records(input, |record| {
        if record == b"kehpt-preview-ready-v1" {
            eprintln!(
                "startup id={first} ready_us={}",
                started.elapsed().as_micros()
            );
        } else if let Some(data) = record.strip_prefix(b"kehpt-preview-v1 ") {
            if let Ok(s) = serde_json::from_slice::<Stages>(data) {
                // An older worker cannot certify that the frame was scalar.
                let vector = s
                    .vector_pixels
                    .map(|n| format!(" vector_pixels={n}"))
                    .unwrap_or_default();
                eprintln!(
                    "stages id={} verify_us={} lookup_us={} disk_hit={} decoded={} decode_us={} resize_us={} store_us={} prepare_us={} draft_us={} adjust_us={} send_us={}{vector}",
                    s.id, s.verify_us, s.lookup_us, s.disk_hit, s.decoded, s.decode_us, s.resize_us,
                    s.store_us, s.prepare_us, s.draft_us, s.adjust_us, s.send_us
                );
            }
        }
    });
}

// Bound memory even when a codec emits an unlimited line without a newline.
// Never treat the tail of an oversized line as a fresh record.
fn records(input: impl Read, mut receive: impl FnMut(&[u8])) {
    let mut reader = BufReader::new(input);
    let mut buf = Vec::with_capacity(1024);
    let mut skip = false;
    loop {
        buf.clear();
        match reader.by_ref().take(1024).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) if buf.last() == Some(&b'\n') => {
                if !skip {
                    receive(&buf[..buf.len() - 1]);
                }
                skip = false;
            }
            _ => skip = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discard_long_lines_and_reject_non_numeric_diagnostics() {
        let mut data = vec![b'x'; 2048];
        data.extend(b"kehpt-preview-ready-v1\ncomplete\ntruncated");
        let mut received = Vec::new();
        records(&data[..], |line| received.push(line.to_owned()));
        assert_eq!(received, [b"complete"]);
        let mut counters = serde_json::json!({
            "id":1,"verify_us":2,"lookup_us":3,"disk_hit":true,"decoded":false,
            "decode_us":0,"resize_us":0,"store_us":0,"prepare_us":4,"draft_us":5,
            "adjust_us":6,"send_us":7
        });
        let previous = serde_json::from_value::<Stages>(counters.clone()).unwrap();
        assert_eq!(previous.vector_pixels, None);
        counters["vector_pixels"] = serde_json::json!(0);
        let scalar = serde_json::from_value::<Stages>(counters.clone()).unwrap();
        assert_eq!(scalar.vector_pixels, Some(0));
        counters["path"] = serde_json::json!("private");
        assert!(serde_json::from_value::<Stages>(counters.clone()).is_err());
        counters.as_object_mut().unwrap().remove("path");
        counters["verify_us"] = serde_json::json!("private");
        assert!(serde_json::from_value::<Stages>(counters).is_err());
    }
}
