//! Flat, aligned avformat producers only. No MLT runtime, XML entities or URLs.
use super::Evidence;
use anyhow::{Result, ensure};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet};

type Issues = BTreeSet<&'static str>;

fn declaration(text: &str) -> bool {
    let Some(mut rest) = text.strip_prefix("<?xml") else {
        return false;
    };
    for (field, wanted) in [("version", "1.0"), ("encoding", "utf-8")] {
        if field == "encoding" && rest.trim() == "?>" {
            return true;
        }
        if !rest.starts_with(char::is_whitespace) {
            return false;
        }
        let Some(value) = rest
            .trim_start()
            .strip_prefix(field)
            .and_then(|v| v.trim_start().strip_prefix('='))
        else {
            return false;
        };
        let value = value.trim_start();
        let Some(quote @ ('\'' | '"')) = value.chars().next() else {
            return false;
        };
        let Some((token, tail)) = value[1..].split_once(quote) else {
            return false;
        };
        if !token.eq_ignore_ascii_case(wanted) {
            return false;
        }
        rest = tail;
    }
    rest.trim() == "?>"
}
fn uint(s: &str) -> bool {
    s == "0"
        || (!s.starts_with('0')
            && (1..=9).contains(&s.len())
            && s.bytes().all(|b| b.is_ascii_digit()))
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_alphabetic()
                || b == b'_'
                || (i > 0 && (b.is_ascii_digit() || b".-".contains(&b)))
        })
}
fn tag(n: Node, key: &str) -> bool {
    n.tag_name().namespace().is_none() && n.has_tag_name(key)
}
fn attrs(node: Node, keys: &[&str]) -> bool {
    node.attributes().len() == keys.len() && keys.iter().all(|k| node.has_attribute(*k))
}
fn profile(n: Node) -> bool {
    !n.children().any(|c| c.is_element())
        && attrs(
            n,
            &[
                "width",
                "height",
                "progressive",
                "frame_rate_num",
                "frame_rate_den",
                "sample_aspect_num",
                "sample_aspect_den",
                "display_aspect_num",
                "display_aspect_den",
                "colorspace",
            ],
        )
        && n.attributes().all(|a| {
            if a.name() == "progressive" {
                matches!(a.value(), "0" | "1")
            } else {
                uint(a.value()) && a.value() != "0"
            }
        })
}
fn literal(raw: &str) -> bool {
    let ext = super::extension(raw);
    raw.trim() == raw
        && !raw.starts_with('/')
        && !raw.chars().any(|c| c < ' ' || ":?#%*[]{}$|\\".contains(c))
        && matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "wav")
}
fn producer(n: Node, refs: &mut Vec<String>, issues: &mut Issues) {
    let mut props: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for child in n.children().filter(Node::is_element) {
        let name = child.attribute("name").unwrap_or("");
        if !tag(child, "property")
            || !attrs(child, &["name"])
            || child.children().any(|c| c.is_element())
            || !matches!(
                name,
                "resource" | "mlt_service" | "audio_index" | "video_index"
            )
        {
            issues.insert("unsupported MLT producer child or property");
            continue;
        }
        let text = child.text().unwrap_or("");
        if matches!(name, "audio_index" | "video_index") && text != "-1" && !uint(text) {
            issues.insert("unsupported MLT stream index");
        }
        props.entry(name).or_default().push(text);
    }
    if props.values().any(|v| v.len() != 1) {
        issues.insert("duplicate MLT property");
    }
    if props.get("mlt_service").is_none_or(|v| v != &["avformat"]) {
        issues.insert("unsupported MLT producer service");
        return;
    }
    let Some(resources) = props.get("resource") else {
        issues.insert("missing MLT resource");
        return;
    };
    for raw in resources {
        if literal(raw) {
            refs.push((*raw).to_owned());
        } else {
            issues.insert("unsupported or empty MLT resource");
        }
    }
}
fn structure(root: Node, issues: &mut Issues) -> Vec<String> {
    let mut nodes = root.children().filter(Node::is_element).collect::<Vec<_>>();
    if nodes.first().is_some_and(|n| tag(*n, "profile")) && !profile(nodes.remove(0)) {
        issues.insert("unsupported MLT profile");
    }
    let tractor = if nodes.last().is_some_and(|n| tag(*n, "tractor")) {
        nodes.pop()
    } else {
        issues.insert("missing final MLT tractor");
        None
    };
    if nodes.is_empty() || nodes.iter().any(|n| !tag(*n, "producer")) {
        issues.insert("unsupported MLT top-level structure");
    }
    let mut refs = Vec::new();
    let mut ends = BTreeSet::new();
    let (mut ids, mut tracks) = (Vec::new(), Vec::new());
    for n in root
        .children()
        .filter(|n| tag(*n, "producer") || tag(*n, "tractor"))
    {
        if !attrs(n, &["id", "in", "out"]) {
            issues.insert("unsupported MLT producer or tractor attributes");
        }
        let id = n.attribute("id");
        if !id.is_some_and(identifier) {
            issues.insert("invalid MLT identifier");
        }
        if n.attribute("in") != Some("0") || !n.attribute("out").is_some_and(uint) {
            issues.insert("unsupported MLT frame range");
        }
        ends.insert(n.attribute("out"));
        if tag(n, "producer") {
            ids.push(id);
            producer(n, &mut refs, issues);
        }
    }
    if ends.len() > 1 {
        issues.insert("unaligned MLT frame ranges");
    }
    if let Some(t) = tractor {
        if t.attribute("id") != root.attribute("producer") || ids.contains(&t.attribute("id")) {
            issues.insert("ambiguous MLT output tractor");
        }
        for n in t.children().filter(Node::is_element) {
            if !tag(n, "track")
                || n.children().any(|c| c.is_element())
                || n.attributes()
                    .any(|a| a.namespace().is_some() || !matches!(a.name(), "producer" | "hide"))
                || !matches!(n.attribute("hide"), None | Some("audio" | "video"))
            {
                issues.insert("unsupported MLT track or tractor child");
                continue;
            }
            tracks.push(n.attribute("producer"));
        }
    }
    ids.sort_unstable();
    tracks.sort_unstable();
    if ids.is_empty() || ids.windows(2).any(|pair| pair[0] == pair[1]) || ids != tracks {
        issues.insert("unresolved, duplicate or unused MLT producer");
    }
    refs
}
pub(super) fn scan(raw: &[u8]) -> Result<Evidence> {
    ensure!(
        raw.len() <= 1024 * 1024,
        "Expected at most 1 MiB of MLT XML"
    );
    let text = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw))?;
    let body = if text.starts_with("<?xml") {
        let Some((h, rest)) = text.split_once("?>") else {
            anyhow::bail!("Invalid XML header");
        };
        ensure!(declaration(&format!("{h}?>")), "Invalid XML header");
        rest
    } else {
        text
    };
    ensure!(
        !["\0", "<!", "<?", "&"].iter().any(|s| body.contains(s)),
        "Blocked XML construct"
    );
    let doc = Document::parse(text).map_err(|_| anyhow::anyhow!("Malformed MLT XML"))?;
    let root = doc.root_element();
    let mut issues = Issues::new();
    let refs = if root.tag_name().namespace().is_some() || !root.has_tag_name("mlt") {
        issues.insert("unsupported MLT document root");
        Vec::new()
    } else {
        if !attrs(root, &["producer"])
            || body.split_whitespace().any(|token| {
                token == "xmlns" || token.starts_with("xmlns:") || token.starts_with("xmlns=")
            })
        {
            issues.insert("unsupported MLT root attributes or namespaces");
        }
        if root.descendants().any(|n| {
            n.is_text()
                && !n.text().unwrap_or("").trim().is_empty()
                && !n
                    .parent()
                    .is_some_and(|p| tag(p, "property") && p.first_child() == Some(n))
        }) {
            issues.insert("unexpected MLT text");
        }
        structure(root, &mut issues)
    };
    Ok(Evidence {
        refs,
        issues: issues.into_iter().map(str::to_owned).collect(),
        alternatives: Vec::new(),
    })
}
