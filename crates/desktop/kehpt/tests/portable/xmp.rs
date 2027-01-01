use super::*;

const SIDECAR: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:m="http://ns.adobe.com/xap/1.0/"
     xmlns:dm="http://ns.adobe.com/xmp/1.0/DynamicMedia/"
     xmlns:l="http://ns.adobe.com/lightroom/1.0/"
     xmlns:d="http://purl.org/dc/elements/1.1/"
     xmlns:e="http://ns.adobe.com/exif/1.0/"
     xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"
     xmlns:other="urn:foreign">
 <r:Description r:about="preview.jpg" m:Rating="2" c:Exposure2012="2"/>
 <r:Description r:about="" m:CreateDate="2026-03-01" dm:pick="1" c:Exposure2012="0.5">
    <d:title><r:Alt>
        <r:li xml:lang="fr">La côte</r:li>
        <r:li xml:lang="x-default">Coast &amp; cliffs</r:li>
    </r:Alt></d:title>
    <d:description><r:Alt><r:li xml:lang="x-default">First light</r:li></r:Alt></d:description>
    <l:hierarchicalSubject><r:Bag><r:li>Places|Norway|Flåm</r:li></r:Bag></l:hierarchicalSubject>
 </r:Description>
 <r:Description>
    <m:Rating>4.0</m:Rating><m:Label>Green</m:Label>
    <e:DateTimeOriginal>2026-02-28T06:45:00+01:00</e:DateTimeOriginal>
    <d:subject><r:Bag><r:li>Flåm</r:li><r:li>Travel</r:li></r:Bag></d:subject>
    <other:archive><r:Description m:Rating="1" dm:pick="-1" m:Label="Old" c:Exposure2012="3">
       <d:title>Old title</d:title><d:subject><r:Bag><r:li>Old</r:li></r:Bag></d:subject>
    </r:Description></other:archive>
 </r:Description>
 <r:Description r:about="another.jpg" m:Rating="0" dm:pick="-1" c:Exposure2012="-2"/>
 </r:RDF></x:xmpmeta>"#;

#[test]
fn folder_reads_only_current_metadata_and_preserves_newer_edits_on_first_save() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let path = d.join("photos/Day 1/a.xmp");
    let photo = d.join("photos/Day 1/a.JPG");
    let original = fs::read(&photo).unwrap();
    fs::write(&path, SIDECAR).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"].clone();
    let mut row = open()[0].clone();
    assert_eq!(row["settings"], json!({"exposure":0.5}));
    assert_eq!(row["title"], "Coast & cliffs");
    assert_eq!(row["caption"], "First light");
    assert_eq!(row["keywords"], json!(["Places / Norway / Flåm", "Travel"]));
    assert_eq!(row["time"], "2026-02-28T06:45:00+01:00");
    assert_eq!(row["label"], "Green");
    assert_eq!(row["star"], 4);
    assert_eq!(row["flag"], 1);
    row["star"] = json!(5);
    let changed = SIDECAR.replace("First light", "Sunrise");
    fs::write(&path, &changed).unwrap();
    let review = invoke(
        d,
        &["save", "photos", "--review-conflicts"],
        Some(&row),
        true,
    );
    assert_eq!(review["written"], false);
    assert_eq!(review["disk"]["caption"], "Sunrise");
    assert!(!d.join("photos/Day 1/a.JPG.kehpt.json").exists());
    invoke(
        d,
        &[
            "save",
            "photos",
            "--keep-both",
            review["conflict"].as_str().unwrap(),
        ],
        Some(&row),
        true,
    );
    let saved = open();
    assert_eq!(saved[0]["caption"], "Sunrise");
    assert_eq!(saved[0]["star"], 4);
    assert_eq!(saved[1]["caption"], "First light");
    assert_eq!(saved[1]["star"], 5);
    assert_eq!(saved[1]["keywords"], row["keywords"]);
    assert_eq!(fs::read(&path).unwrap(), changed.as_bytes());
    assert_eq!(fs::read(photo).unwrap(), original);
    fs::write(&path, SIDECAR).unwrap();
    assert_eq!(open(), saved);
}

#[test]
fn conflicting_decisions_keep_valid_adjustments_and_existing_review_notes() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let data = SIDECAR.replace(
        "dm:pick=\"1\"",
        "dm:pick=\"1\" m:Rating=\"2\" c:CameraProfile=\"Adobe Color\"",
    );
    fs::write(d.join("photos/Day 1/a.xmp"), data).unwrap();
    let row = &invoke(d, &["open", "photos"], None, true)["photos"][0];
    assert_eq!(row["status"], "Partially converted");
    assert_eq!(row["skipped"], json!(["CameraProfile", "Rating"]));
    assert_eq!(row["star"], 0);
    assert_eq!(row["flag"], 1);
    assert_eq!(row["settings"]["exposure"], 0.5);
}

#[test]
fn imported_preset_uses_adobe_default_labels_and_ignores_nested_names() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let preset = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:a="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:f="urn:foreign">
    <r:Description a:Exposure2012="0.25" a:Group="Film">
      <a:Name><r:Alt><r:li xml:lang="es">Luz</r:li><r:li xml:lang="x-default">Light</r:li></r:Alt></a:Name>
      <f:Group>Wrong</f:Group>
      <f:preview><r:Description><a:Name>Wrong</a:Name><a:Group>Wrong</a:Group></r:Description></f:preview>
    </r:Description></r:RDF>"#;
    fs::write(d.join("random.xmp"), format!("\u{feff}{preset}")).unwrap();
    let library = invoke(d, &["presets", "photos", "random.xmp"], None, true);
    let entry = &library["presets"][0];
    assert_eq!(entry["name"], "Light");
    assert_eq!(entry["group"], "Film");
    assert_eq!(entry["skipped"], json!([]));
    assert_eq!(entry["settings"], json!({"exposure":0.25}));
}
