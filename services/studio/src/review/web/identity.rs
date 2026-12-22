//! Optional account binding and the Studio subset of SCIM core users.
//! Trust only the operator's local verification key. No discovery or key fetch.
use super::{DENIED, Failure, INVALID, MISSING, Reply, decode, header, json_reply, ok};
use crate::{
    review::invite,
    vault::{Vault, audit, now},
};
use anyhow::{Context, Result, ensure};
use axum::http::request::Parts;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

struct Issuer {
    name: String,
    audience: String,
    key: DecodingKey,
}
pub(super) struct Profile {
    issuer: Option<Issuer>,
    secret: Option<Zeroizing<String>>,
}
#[derive(Deserialize)]
struct Claims {
    iat: i64,
    exp: i64,
    sub: String,
}

fn bearer(req: &Parts) -> Result<&str> {
    header(req, "authorization")?
        .and_then(|v| v.strip_prefix("Bearer "))
        .context(DENIED)
}

impl Profile {
    pub fn load() -> Result<Self> {
        let issuer = if let Some((name, audience, key)) = invite::issuer()? {
            Some(Issuer {
                name,
                audience,
                key: DecodingKey::from_rsa_pem(&key).context("Invalid issuer verification key")?,
            })
        } else {
            None
        };
        let secret = std::env::var_os("KEHPT_SCIM_SECRET")
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.into_string()
                    .map(Zeroizing::new)
                    .map_err(|_| anyhow::anyhow!("Invalid provisioning secret"))
            })
            .transpose()?;
        if let Some(s) = &secret {
            ensure!(
                s.is_ascii() && s.len() >= 32,
                "Use a strong provisioning secret"
            );
        }
        Ok(Self { issuer, secret })
    }
    pub fn accepts(&self, scope: &Value) -> bool {
        match (&self.issuer, scope.get("issuer"), scope.get("audience")) {
            (_, None, None) => true,
            (Some(i), Some(name), Some(aud)) => name == &i.name && aud == &i.audience,
            _ => false,
        }
    }
    pub fn expires(&self, req: &Parts, subject: &str, limit: i64) -> Result<i64> {
        let Some(issuer) = &self.issuer else {
            return Ok(limit);
        };
        let mut rules = Validation::new(Algorithm::RS256);
        rules.leeway = 0;
        rules.validate_nbf = true;
        rules.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        rules.set_audience(&[&issuer.audience]);
        rules.set_issuer(&[&issuer.name]);
        let Claims { iat, exp, sub } =
            jsonwebtoken::decode::<Claims>(bearer(req)?, &issuer.key, &rules)
                .context(DENIED)?
                .claims;
        let stamp = now();
        ensure!(sub == subject && iat <= stamp && stamp < exp, DENIED);
        Ok(limit.min(exp))
    }
}

const SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
fn schemas() -> Vec<String> {
    vec![SCHEMA.into()]
}
fn enabled() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Member {
    #[serde(default = "schemas")]
    schemas: Vec<String>,
    user_name: String,
    #[serde(default = "enabled")]
    active: bool,
}
fn user(name: &str, active: bool) -> Value {
    json!({"schemas":[SCHEMA],"id":name,"userName":name,"active":active})
}

pub(super) fn provision(
    v: &Vault,
    profile: &Profile,
    req: &Parts,
    path: &[&str],
    data: &[u8],
) -> Result<Reply> {
    let secret = profile.secret.as_ref().context(MISSING)?;
    ensure!(
        bool::from(secret.as_bytes().ct_eq(bearer(req)?.as_bytes())),
        DENIED
    );
    let missing = Failure(404, "Account not found");
    let create = match (req.method.as_str(), path) {
        ("GET", [subject]) => {
            let active: bool =
                v.db.query_row(
                    "SELECT active FROM people WHERE subject=?",
                    [subject],
                    |r| r.get(0),
                )
                .context(missing)?;
            return ok(&user(subject, active));
        }
        ("POST", []) => true,
        ("PUT", [_]) => false,
        _ => return Err(MISSING.into()),
    };
    let m: Member = decode(data)?;
    let sub = m.user_name;
    ensure!(
        (1..=128).contains(&sub.len())
            && sub
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._@-".contains(&b)),
        INVALID
    );
    ensure!(
        m.schemas == [SCHEMA],
        Failure(400, "Only core users supported")
    );
    ensure!(create || path[0] == sub, Failure(400, "Subject mismatch"));
    let db = v.transaction()?;
    let exists = db
        .prepare("SELECT 1 FROM people WHERE subject=?")?
        .exists([&sub])?;
    ensure!(!create || !exists, Failure(409, "Account exists"));
    ensure!(create || exists, missing);
    crate::vault::set_person(&db, &sub, m.active)?;
    let result = user(&sub, m.active);
    audit(&db, "provisioner", "account", &result)?;
    db.commit()?;
    json_reply(if create { 201 } else { 200 }, &result)
}
