//! Read only the photo's RDF subject. A nested description can describe a
//! mask, an embedded preview, or a previous edit with its own decisions.
use super::{CRS, LIMIT, RDF};
use anyhow::{ensure, Context, Result};
use roxmltree::{Document, Node};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const DM: &str = "http://ns.adobe.com/xmp/1.0/DynamicMedia/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const LR: &str = "http://ns.adobe.com/lightroom/1.0/";

pub(crate) fn document(xml: &str) -> Result<Document<'_>> {
    ensure!(xml.len() <= LIMIT, "XMP exceeds 512 KiB");
    let doc = Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            nodes_limit: 24000,
            ..Default::default()
        },
    )
    .context("Invalid XMP document")?;
    // An absent or empty rdf:about describes the current file. If a
    // writer uses paths instead, accept only a single distinct subject.
    if !records(&doc).any(current) {
        let mut subjects = records(&doc).map(about);
        if let Some(name) = subjects.next() {
            ensure!(
                subjects.all(|s| s == name),
                "Multiple XMP subjects without a primary photo"
            );
        }
    }
    Ok(doc)
}

fn about<'a>(node: Node<'a, '_>) -> &'a str {
    node.attribute((RDF, "about")).unwrap_or_default().trim()
}

fn current(node: Node<'_, '_>) -> bool {
    about(node).is_empty()
}

fn records<'a, 'input: 'a>(doc: &'a Document<'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    let root = doc.root_element();
    std::iter::once(root)
        .chain(root.children())
        .find(|n| n.has_tag_name((RDF, "RDF")))
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name((RDF, "Description")) && !n.has_attribute((RDF, "nodeID")))
}

pub(super) fn descriptions<'a, 'input: 'a>(
    doc: &'a Document<'input>,
) -> impl Iterator<Item = Node<'a, 'input>> {
    let primary = records(doc).any(current);
    records(doc).filter(move |n| !primary || current(*n))
}

fn plain<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    (!node.children().any(|c| c.is_element()))
        .then(|| node.text())
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn localized<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    if let Some(value) = plain(node) {
        return Some(value);
    }
    let alt = node.children().find(|n| n.has_tag_name((RDF, "Alt")))?;
    alt.children()
        .filter(|n| n.has_tag_name((RDF, "li")))
        .filter_map(|n| Some((n.attribute((roxmltree::NS_XML_URI, "lang")), plain(n)?)))
        .min_by_key(|(lang, _)| !lang.is_some_and(|s| s.eq_ignore_ascii_case("x-default")))
        .map(|(_, value)| value)
}

fn values<'a, 'input: 'a>(
    doc: &'a Document<'input>,
    ns: &'static str,
    key: &'static str,
) -> impl Iterator<Item = &'a str> {
    descriptions(doc).flat_map(move |n| {
        let attr = n
            .attribute((ns, key))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        attr.into_iter().chain(
            n.children()
                .filter(move |c| c.has_tag_name((ns, key)))
                .filter_map(localized),
        )
    })
}

pub(crate) fn preset_labels(doc: &Document<'_>, name: &mut String, group: &mut String) {
    for (key, target) in [("Name", name), ("Group", group)] {
        if let Some(label) = values(doc, CRS, key).next() {
            label.clone_into(target);
        }
    }
}

fn keywords(doc: &Document<'_>) -> Vec<String> {
    let mut paths = Vec::new();
    let mut flat = Vec::new();
    let mut leaves = BTreeSet::new();
    for field in descriptions(doc)
        .flat_map(|n| n.children())
        .filter(Node::is_element)
    {
        let hierarchy = field.has_tag_name((LR, "hierarchicalSubject"));
        if !hierarchy && !field.has_tag_name((DC, "subject")) {
            continue;
        }
        let entries = field
            .children()
            .filter(|n| n.has_tag_name((RDF, "Bag")) || n.has_tag_name((RDF, "Seq")))
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name((RDF, "li")))
            .filter_map(plain);
        for item in entries {
            if hierarchy {
                let parts: Vec<_> = item
                    .split('|')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                if let Some(&leaf) = parts.last() {
                    leaves.insert(leaf);
                    paths.push(parts.join(" / "));
                }
            } else {
                flat.push(item);
            }
        }
    }
    paths.extend(
        flat.into_iter()
            .filter(|s| !leaves.contains(s))
            .map(str::to_owned),
    );
    paths.sort();
    paths.dedup();
    paths
}

// Compare parsed values so duplicate spellings such as 4 and 4.0 agree.
// Contradictory decisions need review rather than an arbitrary winner.
fn decision(
    numbers: impl Iterator<Item = Option<i64>>,
    key: &str,
    issues: &mut Vec<String>,
) -> Option<i64> {
    let mut agreed = None;
    for n in numbers {
        if n.is_none() || (agreed.is_some() && agreed != n) {
            issues.push(key.into());
            return None;
        }
        agreed = n;
    }
    agreed
}

pub(crate) fn metadata(doc: &Document<'_>, row: &mut Value) {
    for (ns, key, field) in [
        (DC, "title", "title"),
        (DC, "description", "caption"),
        (XMP, "Label", "label"),
    ] {
        if let Some(s) = values(doc, ns, key).next() {
            row[field] = json!(s);
        }
    }
    if let Some(s) = values(doc, EXIF, "DateTimeOriginal")
        .next()
        .or_else(|| values(doc, XMP, "CreateDate").next())
    {
        row["time"] = json!(s);
    }
    let words = keywords(doc);
    if !words.is_empty() {
        row["keywords"] = json!(words);
    }
    let mut issues = Vec::new();
    let rating = decision(
        values(doc, XMP, "Rating").map(|s| {
            let n = s.parse::<f64>().ok()?;
            (n == -1. || (0.0..=5.).contains(&n)).then(|| n.round() as i64)
        }),
        "Rating",
        &mut issues,
    );
    let pick = decision(
        values(doc, DM, "pick")
            .chain(values(doc, DM, "Pick"))
            .chain(values(doc, XMP, "Pick"))
            .map(|s| s.parse::<i64>().ok().filter(|n| (-1..=1).contains(n))),
        "Pick",
        &mut issues,
    );
    if let Some(n) = rating {
        row["star"] = json!(n.max(0));
    }
    match (rating, pick) {
        (Some(-1), Some(1)) => issues.push("Rating and Pick disagree".into()),
        (Some(-1), _) => row["flag"] = json!(-1),
        (_, Some(n)) => row["flag"] = json!(n),
        _ => (),
    }
    if !issues.is_empty() {
        if row["status"] != "Untranslated" {
            row["status"] = json!("Partially converted");
        }
        if let Some(skipped) = row["skipped"].as_array_mut() {
            skipped.extend(issues.into_iter().map(Value::String));
        } else {
            row["skipped"] = json!(issues);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(content: &str) -> Value {
        let xml = format!(
            r#"<r:RDF xmlns:r="{RDF}" xmlns:m="{XMP}" xmlns:d="{DM}" xmlns:c="{DC}" xmlns:l="{LR}" xmlns:other="urn:foreign">
            {content}</r:RDF>"#
        );
        let mut row = json!({"star":0,"flag":0,"keywords":[]});
        metadata(&document(&xml).unwrap(), &mut row);
        row
    }

    #[test]
    fn named_subjects_must_be_unambiguous_and_blank_nodes_are_auxiliary() {
        let xml = format!(
            r#"<r:RDF xmlns:r="{RDF}"><r:Description r:about="one"/><r:Description r:about="two"/></r:RDF>"#
        );
        assert!(document(&xml).is_err());
        let row = read(
            r#"<r:Description r:about="a.nef" m:Rating="4"/>
            <r:Description r:nodeID="preview" m:Rating="1" />
            <r:Description r:about="a.nef" d:pick="1"/>"#,
        );
        assert_eq!(row["star"], 4);
        assert_eq!(row["flag"], 1);
    }

    #[test]
    fn ambiguous_or_invalid_decisions_are_reported_without_guessing() {
        let row = read(
            r#"<r:Description m:Rating="4" d:pick="1"/><r:Description m:Rating="5" d:pick="-1"/>"#,
        );
        assert_eq!(row["star"], 0);
        assert_eq!(row["flag"], 0);
        assert_eq!(row["skipped"], json!(["Rating", "Pick"]));
        let row = read(
            r#"<r:Description m:Rating="NaN"><d:pick>2</d:pick><c:title>Valid title</c:title></r:Description>"#,
        );
        assert_eq!(row["title"], "Valid title");
        assert_eq!(row["skipped"], json!(["Rating", "Pick"]));
        let row = read(r#"<r:Description d:pick="1" m:Rating="-1"/>"#);
        assert_eq!(row["flag"], 0);
        assert_eq!(row["skipped"], json!(["Rating and Pick disagree"]));
    }

    #[test]
    fn handles_rejects_equivalent_values_and_simple_properties() {
        let row = read(r#"<r:Description m:Rating="-1.0" d:pick="0" m:CreateDate="2024-02-25"/>"#);
        assert_eq!(row["star"], 0);
        assert_eq!(row["flag"], -1);
        assert_eq!(row["time"], "2024-02-25");
        let row = read(
            r#"<r:Description m:Rating="4.0" m:Label="Violet" other:Rating="1" other:Label="Blue">
            <m:Rating>4</m:Rating><d:pick> 1 </d:pick>
            <c:description><r:Alt><r:li xml:lang="fr">La fête</r:li></r:Alt></c:description>
        </r:Description>"#,
        );
        assert_eq!(row["star"], 4);
        assert_eq!(row["flag"], 1);
        assert_eq!(row["label"], "Violet");
        assert_eq!(row["caption"], "La fête");
        assert!(row.get("skipped").is_none());
    }

    #[test]
    fn flat_and_hierarchical_keywords_merge_in_either_order() {
        let paths = "<l:hierarchicalSubject><r:Bag><r:li>Places | Moss</r:li><r:li>People|Moss</r:li><r:li>||</r:li></r:Bag></l:hierarchicalSubject>";
        let terms = "<c:subject><r:Seq><r:li>Moss</r:li><r:li>Snow</r:li><r:li>Snow</r:li><other:li>ignore</other:li></r:Seq></c:subject>";
        for pair in [format!("{terms}{paths}"), format!("{paths}{terms}")] {
            let row = read(&format!("<r:Description>{pair}</r:Description>"));
            assert_eq!(
                row["keywords"],
                json!(["People / Moss", "Places / Moss", "Snow"])
            );
        }
    }
}
