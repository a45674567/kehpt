//! Only the explicit notify command may deliver events. One configured HTTPS
//! receiver, no redirects. Mark each event sent only after acknowledgement.
use crate::vault::Vault;
use anyhow::{Context, Result, ensure};
use hmac::{Hmac, Mac};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use sha2::Sha256;
use std::{env, time::Duration};
use zeroize::Zeroizing;

fn drain(
    v: &Vault,
    key: &str,
    slack: bool,
    mut send: impl FnMut(&str, &str, String) -> Result<()>,
) -> Result<Value> {
    ensure!(key.chars().count() >= 32, "Use a strong signing secret");
    let _lock = v.exclusive()?;
    let mut acknowledged = 0;
    let mut stmt =
        v.db.prepare("SELECT id,body FROM outbox WHERE sent=0 ORDER BY rowid")?;
    let events = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, mut body) in events {
        if slack {
            let event: Value = serde_json::from_str(&body)?;
            let kind = event["kind"].as_str().context("Missing event kind")?;
            ensure!(event["id"] == id, "Mismatched event ID");
            body = json!({"text":format!("Kehpt review · {kind} · {id}")}).to_string();
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())
            .map_err(|_| anyhow::anyhow!("Invalid signing key"))?;
        mac.update(body.as_bytes());
        let signature = format!("{:x}", mac.finalize().into_bytes());
        send(&id, &signature, body)?;
        v.db.execute("UPDATE outbox SET sent=1 WHERE id=?", [id])?;
        acknowledged += 1;
    }
    Ok(json!({"delivered":acknowledged}))
}

pub fn deliver(v: &Vault, slack: bool) -> Result<Value> {
    let url =
        Url::parse(&env::var("KEHPT_WEBHOOK_URL").context("No webhook receiver configured")?)?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none(),
        "Use an HTTPS endpoint without URL credentials"
    );
    let key = Zeroizing::new(env::var("KEHPT_SIGNING_KEY").context("Missing signing key")?);
    let client = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(10))
        .build()?;
    drain(v, &key, slack, |id, signature, body| {
        let res = client
            .post(url.clone())
            .header("Content-Type", "application/json")
            .header("Idempotency-Key", id)
            .header("X-Kehpt-Signature", signature)
            .body(body)
            .send()
            .map_err(reqwest::Error::without_url)?;
        ensure!(
            res.status().is_success(),
            "Receiver returned {}",
            res.status()
        );
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acknowledge_individually_and_retry_only_unsent_events() -> Result<()> {
        let work = tempfile::tempdir()?;
        let v = Vault::open(&work.path().join("v"))?;
        for id in ["a", "b"] {
            v.db.execute(
                "INSERT INTO outbox(id,body) VALUES(?,?)",
                [id, &json!({"id":id,"kind":"comment"}).to_string()],
            )?;
        }
        let key = "z".repeat(32);
        let failure = drain(&v, &key, false, |id, signature, body| {
            // Independent HMAC-SHA256 vectors over the exact JSON bodies.
            let expected = match id {
                "a" => "f0b7e714e8f897435966b9482c2969c6841e1e9c348f0556850528e1e50c62a3",
                "b" => "674f08413a8cd7dbfdf1a1900768653b6425e3cefac65d99ef71dc2f26d2bb58",
                _ => unreachable!(),
            };
            assert_eq!(signature, expected);
            assert_eq!(serde_json::from_str::<Value>(&body)?["id"], id);
            ensure!(id == "a", "Unavailable");
            Ok(())
        });
        assert!(failure.is_err());
        let result = drain(&v, &key, true, |id, _, body| {
            assert_eq!(id, "b");
            assert_eq!(
                serde_json::from_str::<Value>(&body)?,
                json!({"text":"Kehpt review · comment · b"})
            );
            Ok(())
        })?;
        assert_eq!(result["delivered"], 1);
        assert_eq!(
            drain(&v, &key, false, |_, _, _| unreachable!())?["delivered"],
            0
        );
        Ok(())
    }
}
