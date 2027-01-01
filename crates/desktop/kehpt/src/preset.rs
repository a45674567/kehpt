//! Map global Camera Raw XMP controls to editable Kehpt settings. Do not
//! interpret local masks, profiles or nested descriptions. Only individual
//! project photos may import crop coordinates. Folder projects can also
//! use manual lens correction in shared presets.
use crate::project::crop::adobe::Frame;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
};

pub(crate) mod xmp;

const CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const LIMIT: usize = 512 * 1024;

pub fn load(path: &Path) -> Result<Value> {
    ensure!(path.is_file(), "Select an XMP file");
    let mut data = String::new();
    File::open(path)?
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut data)?;
    parse(&data)
}

fn read_points(node: roxmltree::Node<'_, '_>) -> Result<Value> {
    let mut elements = node.children().filter(|n| n.is_element());
    let sequence = elements
        .next()
        .filter(|n| n.has_tag_name((RDF, "Seq")))
        .context("Expected an XMP point sequence")?;
    ensure!(elements.next().is_none(), "Ambiguous XMP curve");
    let mut points = Vec::new();
    for child in sequence.children().filter(|c| c.is_element()) {
        ensure!(
            points.len() < 256
                && child.has_tag_name((RDF, "li"))
                && !child.children().any(|c| c.is_element()),
            "Invalid XMP curve sequence"
        );
        let (x, y) = child
            .text()
            .unwrap_or_default()
            .split_once(',')
            .context("Expected an input, output curve pair")?;
        points.push([
            // Validate the channel's range with the rest of its points so
            // an out-of-range coordinate can be isolated during migration.
            x.trim().parse::<i64>().context("Invalid curve input")?,
            y.trim().parse::<i64>().context("Invalid curve output")?,
        ]);
    }
    Ok(json!(points))
}

pub fn parse(xml: &str) -> Result<Value> {
    read_xmp(xml, None, Mode::Strict)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Strict,
    Import,
    /// Keep skipped field names when no usable adjustment survives.
    Report,
}

pub(crate) fn read_xmp(xml: &str, frame: Option<Frame<'_>>, mode: Mode) -> Result<Value> {
    from_document(&xmp::document(xml)?, frame, mode)
}

pub(crate) fn from_document(
    doc: &roxmltree::Document<'_>,
    mut frame: Option<Frame<'_>>,
    mode: Mode,
) -> Result<Value> {
    let xml = doc.input_text();
    let mut curves = BTreeMap::new();
    let mut fields = BTreeMap::new();

    for node in xmp::descriptions(doc) {
        const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
        if let Some(frame) = &mut frame {
            for value in node.attribute((TIFF, "Orientation")).into_iter().chain(
                node.children()
                    .filter(|c| c.has_tag_name((TIFF, "Orientation")))
                    .map(|c| c.text().unwrap_or_default()),
            ) {
                frame.declare(value);
            }
        }
        let attrs = node
            .attributes()
            .filter(|a| a.namespace() == Some(CRS))
            .map(|a| (a.name(), a.value()));
        for child in node
            .children()
            .filter(|c| c.is_element() && c.tag_name().namespace() == Some(CRS))
        {
            let key = child.tag_name().name();
            if matches!(
                key,
                "ToneCurve"
                    | "ToneCurvePV2012"
                    | "ToneCurvePV2012Red"
                    | "ToneCurvePV2012Green"
                    | "ToneCurvePV2012Blue"
            ) {
                let points = read_points(child)?;
                if let Some(previous) = curves.insert(key, points.clone()) {
                    ensure!(previous == points, "Conflicting XMP curves for {key}");
                }
            }
        }
        let children = node
            .children()
            .filter(|c| c.is_element() && c.tag_name().namespace() == Some(CRS))
            .map(|c| (c.tag_name().name(), c.text().unwrap_or_default()));
        for (key, value) in attrs.chain(children) {
            ensure!(key.len() <= 128, "Invalid XMP setting name");
            if let Some(prior) = fields.insert(key, value.trim()) {
                ensure!(prior == value.trim(), "Conflicting XMP values for {key}");
            }
        }
    }
    translate(xml, fields, curves, frame, mode)
}

pub(crate) fn translate<'a>(
    xml: &str,
    mut fields: BTreeMap<&'a str, &'a str>,
    mut curves: BTreeMap<&'a str, Value>,
    frame: Option<Frame<'_>>,
    mode: Mode,
) -> Result<Value> {
    let framing = frame.map(|f| f.import(&mut fields)).unwrap_or_default();
    let mut skipped = BTreeSet::new();
    if let Some(note) = framing.unresolved {
        skipped.insert(note);
    }
    // Manual distortion belongs to the folder project's framing pass.
    // The classic batch editor has no such pass. Keep reporting it there.
    let distortion = if mode != Mode::Strict {
        manual_distortion(&mut fields, frame.is_some())
    } else {
        None
    };
    let mut changes = json!({});
    let mut malformed_switches = BTreeSet::new();
    // An unchecked Lightroom panel can still carry all its slider values.
    // Preserve the values and import its switch for each Kehpt subgroup.
    // Missing switches in a partial preset leave the current state alone.
    for panel in kehpt_render::panels::ALL {
        let Some(name) = panel.lightroom else {
            continue;
        };
        let Some(&raw) = fields.get(name) else {
            continue;
        };
        changes[panel.key] = match raw {
            "true" | "True" | "1" => Value::Bool(true),
            "false" | "False" | "0" => Value::Bool(false),
            _ if mode != Mode::Strict => {
                skipped.insert(name);
                malformed_switches.insert(panel.key);
                continue;
            }
            _ => bail!("Invalid {name}"),
        };
    }
    for name in kehpt_render::panels::ALL.iter().filter_map(|p| p.lightroom) {
        fields.remove(name);
    }
    // A full, active legacy split tone blends the two colours across
    // the frame. A partial preset must leave unlisted controls alone.
    let legacy_split = !fields.keys().any(|key| key.starts_with("ColorGrade"))
        && [
            "SplitToningShadowHue",
            "SplitToningShadowSaturation",
            "SplitToningHighlightHue",
            "SplitToningHighlightSaturation",
        ]
        .iter()
        .all(|key| fields.contains_key(key))
        && [
            "SplitToningShadowSaturation",
            "SplitToningHighlightSaturation",
        ]
        .iter()
        .any(|key| fields[key].parse::<f64>().is_ok_and(|n| n > 0.));
    if legacy_split {
        changes["grade_blending"] = json!(100);
    }
    if curves.contains_key("ToneCurvePV2012") && curves.remove("ToneCurve").is_some() {
        skipped.insert("ToneCurve");
    }
    for (field, points) in curves {
        let channel = match field {
            "ToneCurvePV2012Red" => "red",
            "ToneCurvePV2012Green" => "green",
            "ToneCurvePV2012Blue" => "blue",
            _ => "rgb",
        };
        if mode != Mode::Strict && crate::curves::tables(&json!({(channel):points})).is_err() {
            skipped.insert(field);
            continue;
        }
        changes["point_curves"][channel] = points;
    }
    // Camera Raw sometimes includes both the older and current field.
    for (old, new) in [
        ("Exposure", "Exposure2012"),
        ("Contrast", "Contrast2012"),
        ("Clarity", "Clarity2012"),
    ] {
        if let (Some(&v), Some(&current)) = (fields.get(old), fields.get(new)) {
            let drop = if current.parse::<f64>() == Ok(0.) && v.parse::<f64>() != Ok(0.) {
                new
            } else {
                old
            };
            skipped.insert(drop);
            fields.remove(drop);
        }
    }
    // A partial split set can cross existing boundaries when applied to
    // another photo. Only transfer the boundaries together, independently
    // of the four amount sliders.
    let keys = [
        "ParametricShadowSplit",
        "ParametricMidtoneSplit",
        "ParametricHighlightSplit",
    ];
    let mut splits = [0; 3];
    for (key, split) in keys.into_iter().zip(&mut splits) {
        if let Some(n) = fields
            .get(key)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.fract() == 0. && (1.0..=99.0).contains(n))
        {
            *split = n as u8;
        }
    }
    if kehpt_render::lightcraft::valid_splits(splits) {
        for ((key, field), value) in keys.into_iter().zip(crate::edit::SPLITS).zip(splits) {
            fields.remove(key);
            changes[field] = json!(value);
        }
    }
    let mut sources = BTreeMap::new();
    for (key, value) in fields {
        let colour = crate::edit::MIX.iter().find_map(|component| {
            let band = key.strip_prefix(component)?.strip_prefix("Adjustment")?;
            crate::edit::BANDS
                .contains(&band)
                .then(|| crate::edit::colour_key(component, band))
        });
        let bw = key
            .strip_prefix("GrayMixer")
            .filter(|band| crate::edit::BANDS.contains(band))
            .map(|band| crate::edit::colour_key("bw", band));
        let calibration = kehpt_render::calibration::CONTROLS
            .iter()
            .find_map(|&(field, _, source)| (source == key).then_some(field));
        let setting = if let Some(field) = colour.as_deref().or(bw.as_deref()).or(calibration) {
            field
        } else {
            match key {
                "Whites2012" => "whites",
                "Blacks2012" => "blacks",
                "Vibrance" => "vibrance",
                "SplitToningShadowHue" => "grade_shadow_hue",
                "SplitToningShadowSaturation" => "grade_shadow_sat",
                "ColorGradeShadowLum" => "grade_shadow_lum",
                "ColorGradeMidtoneHue" => "grade_midtone_hue",
                "ColorGradeMidtoneSat" => "grade_midtone_sat",
                "ColorGradeMidtoneLum" => "grade_midtone_lum",
                "SplitToningHighlightHue" => "grade_highlight_hue",
                "SplitToningHighlightSaturation" => "grade_highlight_sat",
                "ColorGradeHighlightLum" => "grade_highlight_lum",
                "ColorGradeGlobalHue" => "grade_global_hue",
                "ColorGradeGlobalSat" => "grade_global_sat",
                "ColorGradeGlobalLum" => "grade_global_lum",
                "SplitToningBalance" => "grade_balance",
                "ColorGradeBlending" => "grade_blending",
                "LuminanceSmoothing" => "noise_luma",
                "LuminanceNoiseReductionDetail" => "noise_luma_detail",
                "LuminanceNoiseReductionContrast" => "noise_luma_contrast",
                "ColorNoiseReduction" => "noise_color",
                "ColorNoiseReductionDetail" => "noise_color_detail",
                "ColorNoiseReductionSmoothness" => "noise_color_smoothness",
                "Sharpness" => "sharpen",
                "SharpenRadius" => "sharpen_radius",
                "SharpenDetail" => "sharpen_detail",
                "SharpenEdgeMasking" => "sharpen_masking",
                "Texture" => "texture",
                "Dehaze" => "dehaze",
                "Clarity" | "Clarity2012" => "clarity",
                "ToneCurve"
                | "ToneCurvePV2012"
                | "ToneCurvePV2012Red"
                | "ToneCurvePV2012Green"
                | "ToneCurvePV2012Blue"
                    if value.is_empty() =>
                {
                    continue
                }
                "Exposure" | "Exposure2012" => "exposure",
                "Contrast" | "Contrast2012" => "contrast",
                "Saturation" => "saturation",
                "Shadows2012" => "shadows",
                "Highlights2012" => "highlights",
                "ParametricShadows" => "curve_shadows",
                "ParametricHighlights" => "curve_highlights",
                "ParametricDarks" => "darks",
                "ParametricLights" => "lights",
                "PostCropVignetteAmount" => "vignette",
                "PostCropVignetteMidpoint" => "midpoint",
                "PostCropVignetteFeather" => "feather",
                "PostCropVignetteRoundness" => "roundness",
                "PostCropVignetteHighlightContrast" => "protect",
                "GrainAmount" => "grain",
                "GrainSize" => "grain_size",
                "GrainFrequency" => "roughness",
                "AutoGrayscaleMix" if matches!(value, "False" | "false" | "0") => continue,
                "ConvertToGrayscale" => "look",
                "Version" | "ProcessVersion" | "PresetType" | "UUID" | "Name" | "Group"
                | "HasSettings" | "HasCrop" => continue,
                _ => {
                    skipped.insert(key);
                    continue;
                }
            }
        };
        // The standalone preset command is strict. During migration retain
        // the source key so a failed control can be reported on its version.
        let converted = scalar(setting, key, value);
        changes[setting] = match mode {
            Mode::Strict => converted?,
            Mode::Import | Mode::Report => {
                sources.insert(setting.to_owned(), key);
                converted.unwrap_or(Value::Null)
            }
        };
    }
    if let Err(err) = validate_changes(&changes) {
        if mode == Mode::Strict {
            return Err(err);
        }
        recover(&mut changes, sources, &mut skipped)?;
    }
    // An unreadable switch cannot supply a usable setting by itself.
    // Keep any recovered sliders dormant, leaving unrelated groups alone.
    for key in malformed_switches {
        if changes
            .as_object()
            .unwrap()
            .keys()
            .any(|field| kehpt_render::panels::switch_for(field) == Some(key))
        {
            changes[key] = Value::Bool(false);
        }
    }
    if let Some(amount) = distortion {
        changes["distortion"] = json!(amount);
    }
    ensure!(
        mode == Mode::Report || frame.is_some() || changes != json!({}),
        "No supported global Camera Raw adjustments"
    );
    if let Some(v) = framing.rotation {
        changes["rotation"] = v;
    }
    if let Some(v) = framing.edges {
        changes["crop"] = v;
    }
    Ok(
        json!({"changes":changes,"skipped":skipped,"sha256":format!("{:x}",Sha256::digest(xml.as_bytes()))}),
    )
}

// Consume only a usable manual slider. Leave profile scales and inactive
// or unreadable fields in the map for the normal skipped-settings report.
fn manual_distortion(fields: &mut BTreeMap<&str, &str>, photo: bool) -> Option<i16> {
    const KEY: &str = "LensManualDistortionAmount";
    let value = fields.get(KEY)?.parse::<f64>().ok()?;
    if value.fract() != 0. {
        return None;
    }
    let amount = kehpt_render::framing::Distortion::checked(value as i16)?.amount();
    if let Some(&enabled) = fields.get("EnableLensCorrections") {
        if !matches!(enabled, "True" | "true" | "1") {
            return None;
        }
        fields.remove("EnableLensCorrections");
    }
    fields.remove(KEY);
    // A preset can intentionally clear an earlier correction. A photo
    // already starts at zero and should not acquire an edit for that.
    (amount != 0 || !photo).then_some(amount)
}

fn scalar(setting: &str, key: &str, value: &str) -> Result<Value> {
    if setting == "look" {
        return match value {
            "True" | "true" | "1" => Ok(json!("mono")),
            "False" | "false" | "0" => Ok(json!("neutral")),
            _ => bail!("Invalid grayscale switch"),
        };
    }
    let number = value
        .parse::<f64>()
        .with_context(|| format!("Invalid {key}"))?;
    ensure!(number.is_finite(), "Invalid {key}");
    if setting.starts_with("grade_")
        || setting.starts_with("noise_")
        || matches!(setting, "sharpen" | "sharpen_detail" | "sharpen_masking")
    {
        ensure!(number.fract() == 0., "Invalid {key}");
    }
    if setting.starts_with("bw_")
        || setting.starts_with("calibration_")
        || matches!(setting, "texture" | "clarity" | "dehaze")
    {
        ensure!(
            (-100.0..=100.0).contains(&number) && number.fract() == 0.,
            "Invalid {key}"
        );
    }
    Ok(match setting {
        "sharpen_radius" => json!(number),
        "exposure" => json!((number * 100.).round() / 100.),
        "contrast" | "saturation" => json!((100. + number.round()) / 100.),
        _ => json!(number.round() as i64),
    })
}

fn validate_changes(changes: &Value) -> Result<()> {
    let mut settings = crate::edit::defaults();
    for (k, v) in changes.as_object().unwrap() {
        settings[k] = v.clone();
    }
    crate::edit::validate(&settings)?;
    Ok(())
}

// Never pair, for instance, an imported saturation with a default hue.
// Only mapped controls reach this fallback, so its cost is bounded by
// the editor's controls even for a file with thousands of unknown keys.
fn family(setting: &str) -> &str {
    match setting {
        s if s.starts_with("grade_") => "grade",
        "calibration_red_hue" | "calibration_red_sat" => "calibration_red",
        "calibration_green_hue" | "calibration_green_sat" => "calibration_green",
        "calibration_blue_hue" | "calibration_blue_sat" => "calibration_blue",
        s if s.starts_with("sharpen") => "sharpen",
        s if s.starts_with("noise_luma") => "noise_luma",
        s if s.starts_with("noise_color") => "noise_color",
        s if s.starts_with("bw_") => "look",
        "vignette" | "midpoint" | "feather" | "roundness" | "protect" => "vignette",
        "grain" | "grain_size" | "roughness" => "grain",
        other => other,
    }
}

fn recover<'a>(
    changes: &mut Value,
    sources: BTreeMap<String, &'a str>,
    skipped: &mut BTreeSet<&'a str>,
) -> Result<()> {
    let mut groups = BTreeMap::new();
    for setting in sources.keys() {
        let group = groups.entry(family(setting)).or_insert_with(|| json!({}));
        group[setting] = changes[setting].clone();
    }
    for (name, group) in groups {
        if validate_changes(&group).is_err() {
            let map = changes.as_object_mut().unwrap();
            for setting in group.as_object().unwrap().keys() {
                skipped.insert(sources[setting]);
                map.remove(setting);
            }
            if name == "grade" {
                // Also remove the implicit blend added for legacy split tone.
                map.remove("grade_blending");
            }
        }
    }
    validate_changes(changes)
}

#[test]
fn manual_lens_correction_is_portable_and_independent_of_profile_scaling() {
    let xml = |fields: &str| {
        format!(
            r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description c:Exposure2012="0.75" {fields}/></r:RDF>"#
        )
    };
    let valid = xml(
        r#"c:LensManualDistortionAmount="+42.0" c:LensProfileDistortionScale="88" c:EnableLensCorrections="True""#,
    );
    let preset = read_xmp(&valid, None, Mode::Import).unwrap();
    assert_eq!(preset["changes"], json!({"exposure":0.75,"distortion":42}));
    assert_eq!(preset["skipped"], json!(["LensProfileDistortionScale"]));
    let classic = parse(&valid).unwrap();
    assert_eq!(classic["changes"], json!({"exposure":0.75}));
    assert!(classic["skipped"]
        .as_array()
        .unwrap()
        .contains(&json!("LensManualDistortionAmount")));
    for invalid in ["-101", "101", "-0.4", "NaN", "1e400", ""] {
        let input = xml(&format!(r#"c:LensManualDistortionAmount="{invalid}""#));
        let preset = read_xmp(&input, None, Mode::Report).unwrap();
        assert_eq!(preset["changes"], json!({"exposure":0.75}));
        assert_eq!(preset["skipped"], json!(["LensManualDistortionAmount"]));
    }
    for disabled in ["False", "false", "0", "bogus"] {
        let input = xml(&format!(
            r#"c:LensManualDistortionAmount="-50" c:EnableLensCorrections="{disabled}""#
        ));
        let preset = read_xmp(&input, None, Mode::Import).unwrap();
        assert_eq!(preset["changes"], json!({"exposure":0.75}));
        assert_eq!(
            preset["skipped"],
            json!(["EnableLensCorrections", "LensManualDistortionAmount"])
        );
    }
}

#[test]
fn recover_independent_import_controls_but_keep_batch_application_strict() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:Exposure2012="0.75" c:Texture="NaN" c:Clarity2012="15"
        c:SplitToningShadowHue="480" c:SplitToningShadowSaturation="12"
        c:SplitToningHighlightHue="42" c:SplitToningHighlightSaturation="18"
        c:ConvertToGrayscale="sometimes" c:GrayMixerBlue="21">
        <c:ToneCurvePV2012Red><r:Seq><r:li>25, 0</r:li><r:li>25, 80</r:li></r:Seq></c:ToneCurvePV2012Red>
        <c:ToneCurvePV2012Blue><r:Seq><r:li>0, 8</r:li><r:li>255, 240</r:li></r:Seq></c:ToneCurvePV2012Blue>
        </r:Description></r:RDF>"#
    );
    assert!(parse(&xml).is_err());
    let result = read_xmp(&xml, None, Mode::Import).unwrap();
    assert_eq!(
        result["changes"],
        json!({"exposure":0.75,"clarity":15,"point_curves":{"blue":[[0,8],[255,240]]}})
    );
    assert_eq!(
        result["skipped"],
        json!([
            "ConvertToGrayscale",
            "GrayMixerBlue",
            "SplitToningHighlightHue",
            "SplitToningHighlightSaturation",
            "SplitToningShadowHue",
            "SplitToningShadowSaturation",
            "Texture",
            "ToneCurvePV2012Red"
        ])
    );
    let outside = xml.replace("25, 80", "255, 280");
    assert_eq!(
        read_xmp(&outside, None, Mode::Import).unwrap()["changes"],
        result["changes"]
    );
    let conflicting = xml.replace(
        "</r:Description>",
        "<c:Texture>10</c:Texture></r:Description>",
    );
    assert!(read_xmp(&conflicting, None, Mode::Import).is_err());
    let invalid = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description c:Exposure2012="4.5"/></r:RDF>"#
    );
    assert!(read_xmp(&invalid, None, Mode::Import).is_err());
}

#[test]
fn translate_namespaced_fields_without_importing_masks() {
    let header = format!(r#"<r:RDF xmlns:r="{RDF}" xmlns:setting="{CRS}">"#);
    let sample = format!(
        r#"{header}<r:Description setting:Exposure2012="+0.31" setting:Contrast2012="-30" setting:PostCropVignetteAmount="-15">
        <setting:Saturation>+20</setting:Saturation>
        <setting:Mask><r:Description setting:Exposure2012="-3"/></setting:Mask>
        </r:Description></r:RDF>"#
    );
    let out = parse(&sample).unwrap();
    assert_eq!(
        out["changes"],
        json!({"exposure":0.31,"contrast":0.7,"saturation":1.2,"vignette":-15})
    );
    assert_eq!(out["skipped"], json!(["Mask"]));
    for bad in ["NaN", "infinity", "+9", ""] {
        assert!(parse(&sample.replace("+0.31", bad)).is_err());
    }
    assert!(parse(&sample.replace(CRS, "other")).is_err());
    assert!(parse(&format!("<!DOCTYPE root>{sample}")).is_err());
}

#[test]
fn basic_and_region_controls_are_independent_and_only_complete_boundaries_transfer() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:Shadows2012="23" c:Highlights2012="-44" c:ParametricShadows="-10" c:ParametricHighlights="8"
        c:ParametricDarks="-17" c:ParametricLights="+33" c:ParametricShadowSplit="15.0"
        c:ParametricMidtoneSplit="40" c:ParametricHighlightSplit="72"/></r:RDF>"#
    );
    let result = parse(&xml).unwrap();
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(
        result["changes"],
        json!({"shadows":23,"highlights":-44,
        "curve_shadows":-10,"curve_highlights":8,"darks":-17,"lights":33,
        "shadow_split":15,"midtone_split":40,"highlight_split":72})
    );
    for bad in ["15", "14", "40.5", "NaN", "100"] {
        let partial = parse(&xml.replace(r#""40""#, &format!(r#""{bad}""#))).unwrap();
        assert_eq!(partial["skipped"].as_array().unwrap().len(), 3);
        assert_eq!(partial["changes"]["curve_shadows"], -10);
        assert_eq!(partial["changes"]["shadows"], 23);
        for key in crate::edit::SPLITS {
            assert!(partial["changes"].get(key).is_none());
        }
    }
    let partial = parse(&xml.replace(r#"c:ParametricMidtoneSplit="40""#, "")).unwrap();
    assert_eq!(partial["skipped"].as_array().unwrap().len(), 2);
    assert!(partial["changes"].get("shadow_split").is_none());
}

#[test]
fn grayscale_mix_keeps_explicit_values_separate_from_colour_adjustments() {
    let sample = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:ConvertToGrayscale="True" c:GrayMixerBlue="-37" c:LuminanceAdjustmentBlue="20"
        c:AutoGrayscaleMix="False" c:GrayMixerOrange="+42"><c:GrayMixerRed>14</c:GrayMixerRed>
        </r:Description></r:RDF>"#
    );
    let result = parse(&sample).unwrap();
    assert_eq!(
        result["changes"],
        json!({"look":"mono","bw_blue":-37,"bw_orange":42,"bw_red":14,"luminance_blue":20})
    );
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(
        parse(&sample.replace("False", "True")).unwrap()["skipped"],
        json!(["AutoGrayscaleMix"])
    );
    let dormant = parse(&sample.replace(r#"c:ConvertToGrayscale="True""#, "")).unwrap();
    assert!(dormant["changes"].get("look").is_none());
    assert_eq!(dormant["changes"]["bw_orange"], 42);
    for invalid in ["NaN", "42.5", "-100.1", "101"] {
        assert!(parse(&sample.replace("-37", invalid)).is_err());
    }
}

#[test]
fn presence_uses_global_settings_and_resolves_legacy_clarity() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:Clarity="-8" c:Clarity2012="+30" c:Dehaze="-23"><c:Texture>-18</c:Texture>
        <c:Mask><r:Description c:Texture="96" c:Clarity2012="-90" c:Dehaze="77"/></c:Mask>
        </r:Description></r:RDF>"#
    );
    let result = parse(&xml).unwrap();
    assert_eq!(
        result["changes"],
        json!({"texture":-18,"clarity":30,"dehaze":-23})
    );
    assert_eq!(result["skipped"], json!(["Clarity", "Mask"]));
    let old = parse(&xml.replace("+30", "0")).unwrap();
    assert_eq!(old["changes"]["clarity"], -8);
    assert_eq!(old["skipped"], json!(["Clarity2012", "Mask"]));
    for bad in ["NaN", "-101", "100.2", "0.5", ""] {
        assert!(parse(&xml.replace("-18", bad)).is_err());
        assert!(parse(&xml.replace("+30", bad)).is_err());
        let invalid = xml.replace("-23", bad);
        assert!(parse(&invalid).is_err());
        let partial = read_xmp(&invalid, None, Mode::Import).unwrap();
        assert_eq!(partial["changes"], json!({"texture":-18,"clarity":30}));
        assert_eq!(partial["skipped"], json!(["Clarity", "Dehaze", "Mask"]));
    }
}

#[test]
fn legacy_split_tones_and_partial_grades_remain_distinct() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description c:SplitToningShadowHue="225"
            c:SplitToningShadowSaturation="40" c:SplitToningHighlightHue="28"
            c:SplitToningHighlightSaturation="33" c:SplitToningBalance="-7">
            <c:Mask><r:Description c:ColorGradeGlobalHue="270"/></c:Mask>
        </r:Description></r:RDF>"#
    );
    let split = parse(&xml).unwrap();
    assert_eq!(split["skipped"], json!(["Mask"]));
    assert_eq!(
        split["changes"],
        json!({"grade_shadow_hue":225,"grade_shadow_sat":40,"grade_highlight_hue":28,
        "grade_highlight_sat":33,"grade_balance":-7,"grade_blending":100})
    );
    let partial = parse(&xml.replace(r#"c:SplitToningHighlightHue="28""#, "")).unwrap();
    assert!(partial["changes"].get("grade_blending").is_none());
    let modern = parse(&xml.replace(
        "<c:Mask>",
        "<c:ColorGradeMidtoneSat>0</c:ColorGradeMidtoneSat><c:Mask>",
    ))
    .unwrap();
    assert!(modern["changes"].get("grade_blending").is_none());
    assert_eq!(modern["changes"]["grade_midtone_sat"], 0);
    for (key, invalid) in [
        ("225", "-1"),
        ("225", "361"),
        ("33", "101"),
        ("33", "0.25"),
        ("-7", "-101"),
        ("40", "NaN"),
    ] {
        assert!(parse(&xml.replace(key, invalid)).is_err());
    }
}

#[test]
fn sharpening_preserves_partial_presets_and_ignores_mask_values() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:SharpenRadius="+1.2" c:Sharpness="150"><c:SharpenDetail>35</c:SharpenDetail>
        <c:Mask><r:Description c:SharpenEdgeMasking="85" c:Sharpness="0"/></c:Mask>
        </r:Description></r:RDF>"#
    );
    let result = parse(&xml).unwrap();
    assert_eq!(
        result["changes"],
        json!({"sharpen":150,"sharpen_radius":1.2,"sharpen_detail":35})
    );
    assert_eq!(result["skipped"], json!(["Mask"]));
    for bad in ["NaN", "0.4", "3.1", "1.29"] {
        assert!(parse(&xml.replace("+1.2", bad)).is_err());
    }
    for bad in ["-1", "151", "30.5"] {
        assert!(parse(&xml.replace("150", bad)).is_err());
    }
}

#[test]
fn noise_families_recover_separately_and_ignore_local_masks() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:LuminanceSmoothing="36" c:LuminanceNoiseReductionDetail="22"
        c:ColorNoiseReduction="17"><c:ColorNoiseReductionSmoothness>0</c:ColorNoiseReductionSmoothness>
        <c:Mask><r:Description c:ColorNoiseReductionDetail="80"/></c:Mask>
        </r:Description></r:RDF>"#
    );
    let result = parse(&xml).unwrap();
    assert_eq!(
        result["changes"],
        json!({"noise_luma":36,"noise_luma_detail":22,"noise_color":17,"noise_color_smoothness":0})
    );
    assert_eq!(result["skipped"], json!(["Mask"]));
    for bad in ["-1", "101", "12.2", "NaN"] {
        let invalid = xml.replace("Detail=\"22", &format!("Detail=\"{bad}"));
        assert!(parse(&invalid).is_err());
        let partial = read_xmp(&invalid, None, Mode::Import).unwrap();
        assert_eq!(
            partial["changes"],
            json!({"noise_color":17,"noise_color_smoothness":0})
        );
        assert_eq!(
            partial["skipped"],
            json!([
                "LuminanceNoiseReductionDetail",
                "LuminanceSmoothing",
                "Mask"
            ])
        );
    }
}

#[test]
fn calibration_recovers_each_primary_separately_and_respects_the_panel() {
    for bad in ["NaN", "2.5", "-101", "101"] {
        let xml = format!(
            r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
                c:GreenHue="-15" c:GreenSaturation="{bad}" c:ShadowTint="-100"
                c:RedHue="100" c:BlueSaturation="38" c:EnableCalibration="False"
                c:HueAdjustmentGreen="22"/></r:RDF>"#
        );
        assert!(parse(&xml).is_err());
        let partial = read_xmp(&xml, None, Mode::Import).unwrap();
        assert_eq!(partial["skipped"], json!(["GreenHue", "GreenSaturation"]));
        assert_eq!(
            partial["changes"],
            json!({
                "calibration_red_hue":100,"calibration_tint":-100,"calibration_blue_sat":38,
                "enable_calibration":false,"hue_green":22
            })
        );
    }
}

#[test]
fn global_panel_switches_ignore_nested_settings_and_preserve_values() {
    let xml = format!(
        r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description
        c:EnableDetail="False" c:Sharpness="89" c:ColorNoiseReduction="50"
        c:EnableToneCurve="0" c:ParametricShadows="20" c:EnableSplitToning="True"
        c:EnableGrayscaleMix="false" c:EnableColorAdjustments="1">
        <c:EnableEffects>false</c:EnableEffects>
        <c:Mask><r:Description c:EnableDetail="True" c:Sharpness="120"/></c:Mask>
    </r:Description></r:RDF>"#
    );
    let parsed = parse(&xml).unwrap();
    assert_eq!(parsed["skipped"], json!(["Mask"]));
    assert_eq!(
        parsed["changes"],
        json!({
            "enable_sharpen":false,"enable_noise":false,"sharpen":89,"noise_color":50,
            "enable_curves":false,"enable_regions":false,"curve_shadows":20,
            "enable_grading":true,"enable_bw":false,"enable_mixer":true,
            "enable_vignette":false,"enable_grain":false
        })
    );
    assert!(translate(
        "",
        BTreeMap::from([("EnableDetail", "unknown")]),
        BTreeMap::new(),
        None,
        Mode::Import
    )
    .is_err());
    let bad = xml.replace("False", "unknown");
    assert!(parse(&bad).is_err());
    let recovered = read_xmp(&bad, None, Mode::Import).unwrap();
    assert_eq!(recovered["skipped"], json!(["EnableDetail", "Mask"]));
    assert_eq!(recovered["changes"], parsed["changes"]);
    let invalid = xml.replace("89", "180");
    assert!(parse(&invalid).is_err());
    let partial = read_xmp(&invalid, None, Mode::Import).unwrap();
    assert_eq!(partial["changes"]["enable_sharpen"], false);
    assert!(partial["changes"].get("sharpen").is_none());
    assert_eq!(partial["skipped"], json!(["Mask", "Sharpness"]));
}
