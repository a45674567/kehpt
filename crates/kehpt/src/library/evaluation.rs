//! Local, read-only evaluation on a labelled deep scan. Never include names,
//! query text, spoken words or media paths in the result.
use super::{find, Find};
use crate::models;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs::File, io::Read, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    drive: String,
    corpus_sha256: Option<String>,
    #[serde(default)]
    queries: Vec<Query>,
    #[serde(default)]
    transcripts: Vec<Transcript>,
    #[serde(default)]
    people: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    #[serde(default)]
    query: String,
    #[serde(default)]
    semantic: bool,
    similar: Option<i64>,
    negative: Option<String>,
    relevant: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transcript {
    asset: i64,
    text: String,
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}

// Levenshtein distance in words using one row of working memory.
fn errors(reference: &[String], actual: &[String]) -> usize {
    let mut row: Vec<_> = (0..=actual.len()).collect();
    for (i, expected) in reference.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, word) in actual.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (diagonal + usize::from(expected != word)).min(1 + old.min(row[j]));
            diagonal = old;
        }
    }
    row[actual.len()]
}

pub fn run(db: &Connection, path: &Path, k: i64) -> Result<Value> {
    let mut data = Vec::new();
    File::open(path)?.take(2_097_153).read_to_end(&mut data)?;
    ensure!(data.len() <= 2_097_152, "Use a reference file up to 2 MiB");
    let truth: Reference =
        serde_json::from_slice(&data).context("Invalid library reference JSON")?;
    ensure!(
        (1..=500)
            .contains(&(truth.queries.len() + truth.transcripts.len() + usize::from(truth.people))),
        "Provide 1–500 reference cases"
    );
    let mut ids = HashSet::new();
    let mut corpus = Sha256::new();
    let mut indexed = 0usize;
    {
        let source = models::index_source(db)?;
        let mut stmt = db.prepare(&format!(
            "SELECT a.id,a.digest,a.depth,v.asset IS NOT NULL FROM assets a
            JOIN drives d ON d.id=a.drive
            LEFT JOIN {source} v ON v.asset=a.id AND v.preview=a.preview AND v.version=?
            WHERE d.name=? AND a.present=1 ORDER BY a.id"
        ))?;
        let mut rows = stmt.query(params![models::VERSION, truth.drive])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let hash = row.get::<_, Option<String>>(1)?.unwrap_or_default();
            ensure!(
                row.get::<_, String>(2)? == "deep"
                    && hash.len() == 64
                    && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "Deep scan the reference drive before evaluation"
            );
            ids.insert(id);
            corpus.update(id.to_le_bytes());
            corpus.update(hash);
            indexed += usize::from(row.get::<_, bool>(3)?);
        }
    }
    ensure!(!ids.is_empty(), "Reference drive is missing or empty");
    let checksum = format!("{:x}", corpus.finalize());
    ensure!(
        truth.corpus_sha256.as_ref().is_none_or(|s| s == &checksum),
        "Reference drive contents or asset IDs changed"
    );
    let mut results = Vec::new();
    let (mut precision, mut recall, mut reciprocal) = (0., 0., 0.);
    for (i, q) in truth.queries.iter().enumerate() {
        let n = i + 1;
        let relevant: HashSet<i64> = q.relevant.iter().copied().collect();
        ensure!(
            !relevant.is_empty() && relevant.len() == q.relevant.len() && relevant.is_subset(&ids),
            "Query {n} needs unique relevant assets on this drive"
        );
        ensure!(
            q.similar.is_some() || !q.query.trim().is_empty(),
            "Query {n} needs text or an example"
        );
        if let Some(example) = q.similar {
            ensure!(
                ids.contains(&example) && !relevant.contains(&example),
                "Query {n} needs a separate example on this drive"
            );
        }
        ensure!(
            !q.semantic || indexed > 0,
            "Index photos first for semantic search"
        );
        let ranked = find(
            db,
            &Find {
                query: q.query.clone(),
                similar: q.similar,
                negative: q.negative.clone(),
                semantic: q.semantic,
                limit: k,
                drive: Some(truth.drive.clone()),
                ..Default::default()
            },
        )
        .with_context(|| format!("Cannot run query {n}"))?;
        let mut hits = 0;
        let mut first = None;
        for (j, row) in ranked.iter().enumerate() {
            if relevant.contains(&row["id"].as_i64().context("Invalid result ID")?) {
                hits += 1;
                first.get_or_insert(j + 1);
            }
        }
        precision += f64::from(hits) / k as f64;
        recall += f64::from(hits) / relevant.len() as f64;
        reciprocal += first.map_or(0., |r| 1. / r as f64);
        results.push(json!({"case":n,"retrieved":ranked.len(),"hits":hits,"relevant":relevant.len(),"first_hit":first}));
    }
    let count = results.len() as f64;
    let mut seen = HashSet::new();
    let mut speech = Vec::new();
    let (mut total, mut edits) = (0, 0);
    let mut budget = 80_000_000usize;
    for (i, t) in truth.transcripts.iter().enumerate() {
        let n = i + 1;
        ensure!(
            ids.contains(&t.asset) && seen.insert(t.asset),
            "Transcript {n} needs a unique asset on this drive"
        );
        let body:String=db.query_row("SELECT body FROM speech WHERE asset=? AND version=? AND length(CAST(body AS BLOB))<=2097152",
            params![t.asset,models::SPEECH],|row|row.get(0)).with_context(||format!("Transcript {n} needs current speech output up to 2 MiB"))?;
        let expected = words(&t.text);
        ensure!(!expected.is_empty(), "Transcript {n} needs reference words");
        let actual = words(&body);
        budget = budget
            .checked_sub(expected.len().saturating_mul(actual.len()))
            .context(
                "Too many word comparisons. Split into shorter clips or separate evaluations.",
            )?;
        let distance = errors(&expected, &actual);
        total += expected.len();
        edits += distance;
        speech.push(
            json!({"case":n,"words":expected.len(),"errors":distance,"actual_words":actual.len()}),
        );
    }
    let people = truth
        .people
        .then(|| crate::people::evaluate(db, &truth.drive, k as usize))
        .transpose()?;
    Ok(json!({
        "people":people,
        "corpus_sha256":checksum,"assets":ids.len(),"semantic_indexed":indexed,
        "search":(!results.is_empty()).then(||json!({"k":k,"mean_precision":precision/count,"mean_recall":recall/count,"mean_reciprocal_rank":reciprocal/count,"cases":results})),
        "speech":(total>0).then(||json!({"reference_words":total,"errors":edits,"word_error_rate":edits as f64/total as f64,"cases":speech}))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_word_edits_and_normalize_case() {
        let reference = words("Deux, trois — CAFÉ!");
        assert_eq!(errors(&reference, &words("deux trois café")), 0);
        assert_eq!(errors(&reference, &words("deux quatre café")), 1);
        assert_eq!(errors(&reference, &words("un deux trois café")), 1);
        assert_eq!(errors(&reference, &words("deux café")), 1);
        assert_eq!(errors(&reference, &[]), 3);
        assert_eq!(errors(&words("yes"), &words("no no no")), 3);
    }
}

#[cfg(test)]
#[test]
fn rank_known_vectors_and_measure_speech_without_disclosing_text() -> Result<()> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(include_str!("../catalog.sql"))?;
    db.execute("INSERT INTO drives(id,name) VALUES(1,'Private')", [])?;
    for id in 1..=4 {
        let name = format!("private-{id}.jpg");
        db.execute("INSERT INTO assets(id,drive,path,digest,depth,present,preview) VALUES(?,1,?,?,'deep',1,?)",params![id,name,format!("{id:064x}"),name])?;
        let mut vector = [0f32; 512];
        vector[usize::from(id == 2)] = 1.;
        let data: Vec<_> = vector.iter().flat_map(|x| x.to_le_bytes()).collect();
        db.execute(
            "INSERT INTO photo_vectors VALUES(?,?,?,?)",
            params![id, name, models::VERSION, data],
        )?;
    }
    db.execute(
        "INSERT INTO speech VALUES(1,?,NULL,'en','Personal words here','[]')",
        [models::SPEECH],
    )?;
    db.execute(
        "INSERT INTO speech VALUES(2,?,NULL,'en','Hello','[]')",
        [models::SPEECH],
    )?;
    db.execute_batch(
        "INSERT INTO face_scans SELECT id,preview,80,80 FROM assets;
        INSERT INTO face_regions(asset,x,y,width,height,signature,person)
        VALUES(1,0,0,10,10,0,'Private One'),(2,0,0,10,10,1,'Private Two'),
        (3,0,0,10,10,3,'Private One'),(4,0,0,10,10,1,'Private Two'),
        (4,0,0,10,10,0,NULL),(4,0,0,10,10,0,'Solo');",
    )?;
    let fixture = tempfile::tempdir()?;
    let file = fixture.path().join("cases.json");
    let mut cases = json!({"drive":"Private","people":true,"queries":[
        {"similar":1,"semantic":true,"relevant":[4,2]},
        {"similar":1,"semantic":true,"relevant":[3]},
        {"query":"nothing","relevant":[4]}],
        "transcripts":[{"asset":1,"text":"Personal notes here."},{"asset":2,"text":"hello!"}]});
    std::fs::write(&file, cases.to_string())?;
    let report = run(&db, &file, 2)?;
    assert_eq!(report["semantic_indexed"], 4);
    assert_eq!(report["people"]["eligible"], 4);
    assert_eq!(report["people"]["top_one"], 0.5);
    assert_eq!(report["people"]["hit_rate"], 0.5);
    assert_eq!(report["people"]["labelled_faces"], 5);
    let search = &report["search"];
    assert_eq!(search["cases"][0]["first_hit"], 2);
    assert_eq!(search["cases"][2]["first_hit"], Value::Null);
    assert_eq!(search["mean_precision"], 1. / 3.);
    assert_eq!(search["mean_recall"], 0.5);
    assert_eq!(search["mean_reciprocal_rank"], 0.5);
    assert_eq!(report["speech"]["word_error_rate"], 0.25);
    for private in ["private", "personal", "nothing", "hello"] {
        assert!(!report.to_string().to_lowercase().contains(private));
    }
    cases["corpus_sha256"] = report["corpus_sha256"].clone();
    std::fs::write(&file, cases.to_string())?;
    assert_eq!(run(&db, &file, 2)?, report);
    db.execute("UPDATE assets SET digest=? WHERE id=4", ["b".repeat(64)])?;
    assert!(run(&db, &file, 2)
        .unwrap_err()
        .to_string()
        .contains("changed"));
    Ok(())
}
