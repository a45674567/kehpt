//! Offline order requests. Always reprice against a private gallery snapshot.
//! A request neither confirms a sale nor authorises fulfilment.
use crate::{edit, storage::*};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prices {
    currency: String,
    products: Vec<Product>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Product {
    code: String,
    name: String,
    kind: Kind,
    cents: u64,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Print,
    Digital,
}

impl Prices {
    pub fn parse(raw: Value) -> Result<Self> {
        let p: Self = serde_json::from_value(raw).context("Invalid price list")?;
        ensure!(
            matches!(
                p.currency.as_str(),
                "USD" | "EUR" | "AUD" | "GBP" | "CAD" | "NZD" | "CHF" | "SGD" | "ZAR" | "INR"
            ),
            "Unsupported currency"
        );
        ensure!((1..=12).contains(&p.products.len()), "Choose 1–12 products");
        let mut codes = HashSet::new();
        for product in &p.products {
            ensure!(
                (1..=32).contains(&product.code.len())
                    && product
                        .code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                    && codes.insert(&product.code),
                "Use unique product codes with letters, numbers, underscores or hyphens"
            );
            ensure!(
                !product.name.trim().is_empty()
                    && product.name.len() <= 120
                    && !product.name.chars().any(char::is_control),
                "Invalid product name"
            );
            ensure!(
                (1..=1_000_000).contains(&product.cents),
                "Use 1–1,000,000 cents per product"
            );
        }
        Ok(p)
    }
    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(read_json(path, 32768)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    gallery_id: String,
    currency: String,
    subtotal_cents: u64,
    items: Vec<Line>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    file: String,
    code: String,
    quantity: u64,
}

pub fn quote(project: &Path, request: &Path, out: &Path) -> Result<Value> {
    let dir = root(project)?;
    let target = destination(out)?;
    ensure!(
        !target.starts_with(&dir) && crate::photo::ext(&target) == "json",
        "Save a new JSON quote outside the shoot"
    );
    let r: Request =
        serde_json::from_value(read_json(request, 512 * 1024)?).context("Invalid order request")?;
    ensure!(
        r.gallery_id.len() == 32 && r.gallery_id.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid gallery ID"
    );
    ensure!(
        (1..=1000).contains(&r.items.len()),
        "Request must contain 1–1,000 lines"
    );
    let db = db(&dir, false, false)?;
    let prices = Prices::parse(meta(&db, &format!("proof-prices:v1:{}", r.gallery_id))?)
        .context("Gallery has no valid price list in this project")?;
    ensure!(
        r.currency == prices.currency,
        "Currency differs from the gallery"
    );
    let issued = meta(&db, &format!("proof:v1:{}", r.gallery_id))?;
    let mut pairs = HashSet::new();
    let mut sources = HashMap::new();
    let mut digital = Vec::new();
    let mut lines = Vec::new();
    let mut total = 0u64;
    for line in &r.items {
        let proof = &issued[&line.file];
        let id = proof["id"]
            .as_i64()
            .context("Photo not issued in this gallery")?;
        ensure!(
            pairs.insert((id, &line.code)),
            "Duplicate product for a photo"
        );
        let product = prices
            .products
            .iter()
            .find(|p| p.code == line.code)
            .context("Unknown gallery product")?;
        ensure!(
            (1..=99).contains(&line.quantity)
                && (product.kind == Kind::Print || line.quantity == 1),
            "Invalid quantity"
        );
        sources.insert(id, text(&proof["digest"]));
        if product.kind == Kind::Digital && !digital.contains(&line.file) {
            digital.push(line.file.clone());
        }
        // At most 1,000 lines of 99 units at 1,000,000 cents each.
        let amount = product.cents * line.quantity;
        total += amount;
        lines.push(json!({"photo":id,"file":line.file,"product":product,"quantity":line.quantity,"amount_cents":amount}));
    }
    ensure!(
        total == r.subtotal_cents,
        "Subtotal differs from the issued price list"
    );
    for (id, hash) in sources {
        let path = edit::original(&dir, &db, id)?;
        ensure!(digest(&path)? == hash, "Original changed since proofing");
        crate::recovery::check(&db, id, &path, hash)?;
    }
    let output = json!({"status":"quote","gallery_id":r.gallery_id,"currency":prices.currency,"subtotal_cents":total,"items":lines,"favourites":digital});
    write_json(&target, &output, false)?;
    Ok(
        json!({"manifest":target,"quote":format!("{} {}.{:02}",prices.currency,total/100,total%100),"lines":r.items.len()}),
    )
}
