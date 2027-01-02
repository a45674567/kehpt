//! One private Fit frame for the on-photo mixer. Never put its pixels in
//! the display, scope or delivery caches.
use super::*;

fn input_settings(settings: &Value) -> Value {
    // Match project::render_pixels through the contrast/saturation loop in
    // edit::render. Keep framing so the sample lines up with the edited Fit
    // image. Missing downstream settings use the engine's neutral defaults.
    let mut input = settings.clone();
    if let Some(fields) = input.as_object_mut() {
        fields.retain(|key, _| {
            matches!(
                key.as_str(),
                "linear"
                    | "spots"
                    | "gradients"
                    | "crop"
                    | "rotation"
                    | "distortion"
                    | "exposure"
                    | "look"
                    | "contrast"
                    | "saturation"
                    | "point_curves"
                    | "enable_curves"
                    | "enable_calibration"
            ) || key.starts_with("calibration_")
        });
    }
    input
}

impl Cache {
    pub(in crate::darkroom) fn mixer_input(
        &mut self,
        ctx: &Context,
        root: &str,
        row: &Value,
    ) -> Receiver<Result<image::RgbImage, String>> {
        let (tx, rx) = mpsc::channel();
        // At most one sampling job, including a cancelled CLI fallback.
        if self.sampling.upgrade().is_some() {
            let _ = tx.send(Err("Still preparing colours. Try again in a moment.".into()));
            return rx;
        }
        let running = std::sync::Arc::new(());
        self.sampling = std::sync::Arc::downgrade(&running);
        let ticket = std::env::var_os("KEHPT_DISABLE_PREVIEW_WORKER")
            .is_none()
            .then(|| self.worker.ticket());
        let root = root.to_owned();
        let payload = json!({"path":row["path"],"source":row["source"],"stamp":row["stamp"],
                "id":row["id"],"revision":row["revision"],"settings":input_settings(&row["settings"])});
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let args = vec![
                "project".into(),
                "detail".into(),
                root.clone(),
                "--edge".into(),
                "1600".into(),
            ];
            let result = worker::render(
                ticket.as_ref(),
                &root,
                Size::HistogramFit,
                &payload,
                engine,
                || call(&args, Some(&payload), &progress::Progress::new(&args), None),
            )
            .unwrap_or_else(|| Err("Colour sampling cancelled.".into()))
            .and_then(|bytes| {
                let ([w, h], rgb) = fit_frame(&bytes, 1600)?;
                let input = image::RgbImage::from_raw(w as u32, h as u32, rgb.to_vec())
                    .ok_or_else(|| "Invalid colour frame.".to_string());
                if let Some(ticket) = ticket {
                    ticket.recycle(bytes);
                }
                input
            });
            drop(running);
            let _ = tx.send(result);
            wake.request_repaint();
        });
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_includes_repairs_masks_curves_and_framing_but_no_finishing() {
        let prior = json!({"linear":{"warmth":5},"spots":[{}],"gradients":[{}],"crop":[0,0,1,1],
            "rotation":1,"distortion":-20,"exposure":0.5,"look":"warm","contrast":1.1,
            "saturation":0.9,"point_curves":{},"enable_curves":false,
            "enable_calibration":true,"calibration_red_sat":42});
        let mut edited = prior.clone();
        for k in [
            "hue_blue",
            "saturation_red",
            "luminance_green",
            "vibrance",
            "grade_global_lum",
            "grain",
            "whites",
            "clarity",
            "sharpen",
            "noise_luma",
            "darks",
        ] {
            edited[k] = json!(26);
        }
        assert_eq!(input_settings(&edited), prior);
    }
}
