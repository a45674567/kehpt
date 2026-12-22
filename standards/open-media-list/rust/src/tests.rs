use super::*;
use std::fs;

#[test]
fn corpus() -> Result<()> {
    let dir = Path::new("../conformance");
    let suite: Value = serde_json::from_slice(&fs::read(dir.join("cases.json"))?)?;
    let cases = suite["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["file"].as_str().unwrap();
        let bytes = read_list(&dir.join(name))?;
        let result = parse(&bytes).and_then(|db| validate(&db).map(|index| (db, index)));
        if case["valid"] == false {
            assert!(result.is_err(), "accepted {name}");
            continue;
        }
        let (db, _) = result.unwrap_or_else(|e| panic!("rejected {name}: {e}"));
        let report = List::decode(&bytes)?.plan(case["select"].as_str())?;
        assert_eq!(report, case["plan"], "{name}");
        let out = encode(&db);
        assert!(out.starts_with("Open Media List 0.5\n"));
        let reread = parse(out.as_bytes())?;
        validate(&reread)?;
        assert_eq!(db, reread, "{name}");
    }
    Ok(())
}

#[test]
fn external_inventory() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("oml-{}", Uuid::new_v4()));
    fs::create_dir(&dir)?;
    let source = dir.join("clip.bin");
    let list = dir.join("new.ml");
    fs::write(&source, b"abc")?;
    create(&source, &list)?;
    let bytes = read_list(&list)?;
    let db = parse(&bytes)?;
    validate(&db)?;
    let report = List::decode(&bytes)?.plan(Some("data/clip.bin"))?;
    assert_eq!(report["externalBytes"], "3");
    assert!(List::decode(&bytes)?.plan(Some("data/CLIP.bin")).is_err());
    assert_eq!(
        db[report["selected"][0].as_str().unwrap()].get("sha256"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(create(&source, &list).is_err());
    assert_eq!(read_list(&list)?, bytes);
    fs::remove_file(source)?;
    fs::remove_file(list)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn strict_values() {
    assert!(wire::identity(
        "urn:uuid:11111111-1111-8111-b111-111111111111"
    ));
    assert!(!wire::identity(
        "urn:uuid:11111111-1111-8111-B111-111111111111"
    ));
    assert!(validate::portable("abc/conclusion.tmp"));
    assert!(!validate::portable("abc/cOm1.out.mov"));
    assert!(!validate::portable("abc//d"));
}
