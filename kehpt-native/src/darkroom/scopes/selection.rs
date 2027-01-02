//! One optional measurement job per workspace. Changing the photo, edit
//! or selected mask hides the previous measurement immediately.
use super::*;

const EDGE: usize = 1600;

#[derive(Clone)]
struct Request {
    root: String,
    photo: Value,
    index: usize,
}

impl Request {
    fn new(root: &str, row: &Value, index: usize) -> Self {
        Self {
            root: root.into(),
            photo: json!({"path":row["path"],"source":row["source"],"stamp":row["stamp"],"revision":row["revision"],"id":row["id"],"settings":row["settings"]}),
            index,
        }
    }
    fn matches(&self, root: &str, row: &Value, index: usize) -> bool {
        self.index == index
            && self.root == root
            && ["path", "stamp", "source", "id", "revision", "settings"]
                .iter()
                .all(|&key| self.photo[key] == row[key])
    }
    fn run(&self) -> Result<Reading, String> {
        let args = vec![
            "project".into(),
            "detail".into(),
            self.root.clone(),
            "--edge".into(),
            EDGE.to_string(),
            "--scope-mask".into(),
            self.index.to_string(),
        ];
        let bytes = call(
            &args,
            Some(&self.photo),
            &progress::Progress::new(&args),
            None,
        )?;
        read(&bytes)
    }
}

struct Reading {
    hist: Arc<Histogram>,
    total: usize,
    means: [f64; 3],
}

fn read(bytes: &[u8]) -> Result<Reading, String> {
    if bytes.len() < 12 || &bytes[..4] != b"KHS1" {
        return Err("Expected a masked preview".into());
    }
    let w = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if w.min(h) == 0 || w.max(h) > EDGE || bytes.len() != 12 + w * h * 4 {
        return Err("Incomplete masked preview".into());
    }
    let (pixels, coverage) = bytes[12..].split_at(3 * w * h);
    let hist = Histogram::region(pixels, Some(w), Some(coverage));
    let mut sums = [0u64; 3];
    for (p, &v) in pixels.as_chunks::<3>().0.iter().zip(coverage) {
        if v >= 128 {
            for c in 0..3 {
                sums[c] += u64::from(p[c]);
            }
        }
    }
    let means = sums.map(|s| s as f64 / f64::from(hist.count.max(1)));
    Ok(Reading {
        hist: Arc::new(hist),
        total: w * h,
        means,
    })
}

#[derive(Default)]
pub(in crate::darkroom) struct Reader {
    pub(super) enabled: bool,
    pending: Option<(Request, Receiver<Result<Reading, String>>)>,
    ready: Option<(Request, Result<Reading, String>)>,
}

impl Reader {
    pub(in crate::darkroom) fn control(&mut self, ui: &mut Ui) -> bool {
        theme::check(ui,&mut self.enabled,"Measure selected mask")
            .on_hover_text("Include pixels with at least 50% coverage before opacity. Clipping warnings still check the whole photo.");
        self.enabled
    }

    fn update(&mut self, ctx: &Context, root: &str, row: &Value, index: usize) {
        if let Some((_, rx)) = &self.pending {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Mask measurement stopped".into()),
            };
            let (completed, _) = self.pending.take().unwrap();
            if completed.matches(root, row, index) {
                self.ready = Some((completed, result));
            }
        }
        if self
            .ready
            .as_ref()
            .is_some_and(|(k, _)| k.matches(root, row, index))
        {
            return;
        }
        self.ready = None;
        let (tx, rx) = mpsc::channel();
        let request = Request::new(root, row, index);
        self.pending = Some((request.clone(), rx));
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(request.run());
            wake.request_repaint();
        });
    }

    pub(in crate::darkroom) fn show(
        &mut self,
        ui: &mut Ui,
        root: &str,
        row: &Value,
        index: usize,
    ) -> Option<Arc<Histogram>> {
        self.update(ui.ctx(), root, row, index);
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Measuring mask…");
            });
            return None;
        }
        if let Some((_, Err(error))) = &self.ready {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button("Try again").clicked() {
                self.ready = None;
                ui.ctx().request_repaint();
            }
            return None;
        }
        let data = self.ready.as_ref()?.1.as_ref().ok()?;
        if data.hist.count == 0 {
            ui.weak("No pixels reach 50% coverage in this crop.");
            return None;
        }
        let percent = 100. * f64::from(data.hist.count) / data.total as f64;
        let [r, g, b] = data.means;
        ui.label(format!("Mask {}  ·  {percent:.1}% of preview", index + 1));
        ui.weak(format!("Mean   R {r:.1}   G {g:.1}   B {b:.1}"));
        Some(data.hist.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_threshold_preserves_columns_and_rejects_invalid_frames() {
        let mut raw = b"KHS1".to_vec();
        raw.extend(3u32.to_le_bytes());
        raw.extend(1u32.to_le_bytes());
        raw.extend([255, 0, 255, 12, 36, 48, 54, 62, 88, 127, 128, 255]);
        let data = read(&raw).unwrap();
        assert_eq!(data.hist.count, 2);
        assert_eq!(data.hist.low[0] + data.hist.high[0], 0);
        assert_eq!(data.means, [33., 49., 68.]);
        let plots = &data.hist.spatial.as_ref().unwrap().plots;
        assert!(plots.density[..128 * 3 * 4]
            .iter()
            .step_by(3)
            .all(|&n| n == 0));
        assert!(!data.hist.has_clipping());
        raw[21..].fill(0);
        assert_eq!(read(&raw).unwrap().hist.count, 0);
        assert!(read(&raw[..23]).is_err());
        raw[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&raw).is_err());
        assert!(read(b"KHP1").is_err());
    }

    #[test]
    #[ignore = "requires the kehpt engine beside the desktop test executable"]
    fn selected_mask_reads_the_edited_half_of_a_real_preview() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bands.jpg");
        image::RgbImage::from_fn(128, 64, |x, _| {
            image::Rgb::<u8>(if x < 64 {
                [45, 60, 110]
            } else {
                [155, 140, 90]
            })
        })
        .save(&path)
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let root = root.path().to_str().unwrap();
        let mut row = json!({"path":"bands.jpg","settings":{"gradients":[
            {"shape":"linear","start":[0.25,0.5],"end":[0.75,0.5],"invert":false,"feather":100,"exposure":1.0,"saturation":0,"opacity":0}
        ]}});
        let measure = |row: &Value| Request::new(root, row, 0).run().unwrap();
        let first = measure(&row);
        assert_eq!(first.hist.count as usize * 2, first.total);
        assert!((first.means[0] - 45.).abs() < 4.);
        row["settings"]["gradients"][0]["invert"] = json!(true);
        row["settings"]["rotation"] = json!([1, 0]);
        let other = measure(&row);
        assert_eq!(other.hist.count, first.hist.count);
        assert!((other.means[0] - 155.).abs() < 4.);
        row["settings"]["exposure"] = json!(-1.);
        assert!(measure(&row).means[0] < other.means[0] - 20.);
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert!(!std::path::Path::new(root)
            .join("bands.jpg.kehpt.json")
            .exists());
    }

    #[test]
    fn mask_key_ignores_stars_but_tracks_changes_to_the_preview() {
        let mut row = json!({"path":"a.jpg","stamp":33,"settings":{"exposure":1.0}});
        let key = Request::new("root", &row, 0);
        row["star"] = json!(3);
        assert!(key.matches("root", &row, 0));
        assert!(!key.matches("root", &row, 1));
        assert!(!key.matches("other", &row, 0));
        for field in ["revision", "id"] {
            let mut other = row.clone();
            other[field] = json!("other");
            assert!(!key.matches("root", &other, 0));
        }
        row["settings"]["exposure"] = json!(0.9);
        assert!(!key.matches("root", &row, 0));
        let (tx, rx) = mpsc::channel();
        tx.send(Err("stale error".into())).unwrap();
        let mut reader = Reader {
            enabled: true,
            pending: Some((Request::new("root", &row, 0), rx)),
            ready: Some((key.clone(), Err("current error".into()))),
        };
        reader.update(&Context::default(), "root", &key.photo, 0);
        assert!(reader.pending.is_none());
        assert_eq!(reader.ready.unwrap().1.err().unwrap(), "current error");
    }
}
