//! Reversible Develop switches. A Lightroom panel may span two groups
//! that can be edited and synced independently in Kehpt.
pub struct Panel {
    pub key: &'static str,
    pub label: &'static str,
    pub lightroom: Option<&'static str>,
}

const fn panel(key: &'static str, label: &'static str, lightroom: &'static str) -> Panel {
    Panel {
        key,
        label,
        lightroom: Some(lightroom),
    }
}

pub const ALL: &[Panel] = &[
    panel("enable_curves", "Point curves", "EnableToneCurve"),
    panel("enable_regions", "Curve regions", "EnableToneCurve"),
    panel("enable_mixer", "Colour mixer", "EnableColorAdjustments"),
    panel("enable_bw", "B&W mix", "EnableGrayscaleMix"),
    Panel {
        key: "enable_presence",
        label: "Presence",
        lightroom: None,
    },
    panel("enable_grading", "Colour grading", "EnableSplitToning"),
    panel("enable_calibration", "Calibration", "EnableCalibration"),
    panel("enable_noise", "Noise reduction", "EnableDetail"),
    panel("enable_sharpen", "Sharpening", "EnableDetail"),
    panel("enable_vignette", "Vignette", "EnableEffects"),
    panel("enable_grain", "Film grain", "EnableEffects"),
];

/// Includes only the global controls applied by a panel. In particular,
/// switching off the mixer must leave basic saturation and vibrance alone.
pub fn switch_for(field: &str) -> Option<&'static str> {
    Some(match field {
        "point_curves" => "enable_curves",
        "curve_shadows" | "darks" | "lights" | "curve_highlights" | "shadow_split"
        | "midtone_split" | "highlight_split" => "enable_regions",
        "texture" | "clarity" | "dehaze" => "enable_presence",
        "vignette" | "midpoint" | "feather" | "roundness" | "protect" => "enable_vignette",
        "grain" | "grain_size" | "roughness" => "enable_grain",
        _ if field.starts_with("bw_") => "enable_bw",
        _ if field.starts_with("hue_")
            || field.starts_with("saturation_")
            || field.starts_with("luminance_") =>
        {
            "enable_mixer"
        }
        _ if field.starts_with("grade_") => "enable_grading",
        _ if field.starts_with("calibration_") => "enable_calibration",
        _ if field.starts_with("noise_") => "enable_noise",
        _ if crate::sharpen::KEYS.contains(&field) => "enable_sharpen",
        _ => return None,
    })
}
