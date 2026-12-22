//! Integer microdollar rates and nanodollar reservations. A read is charged
//! before it starts, including failed reads. Range counts never expand per byte.
use crate::{
    files,
    manifest::Package,
    vault::{Vault, audit},
};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

pub const BLOCK: u64 = 64 * 1024 * 1024;
const OVERFLOW: &str = "Forecast exceeds supported range";

#[derive(Subcommand)]
pub enum Costs {
    Status,
    Set {
        rates: PathBuf,
    },
    Forecast {
        manifest: PathBuf,
        #[arg(long)]
        rates: PathBuf,
        #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u64).range(1..))]
        months: u64,
        #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u64).range(1..))]
        copies: u64,
        #[arg(long, default_value_t = 1)]
        downloads: u64,
        #[arg(long,default_value_t=BLOCK,value_parser=clap::value_parser!(u64).range(65536..=BLOCK))]
        part_bytes: u64,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    #[serde(rename = "storageUsdPerGBMonth")]
    storage: String,
    #[serde(rename = "egressUsdPerGB")]
    egress: String,
    #[serde(rename = "readUsdPer1000")]
    read: String,
    #[serde(rename = "monthlyPullLimitUsd")]
    limit: String,
}

struct Price {
    storage: u128,
    egress: u128,
    read: u128,
    limit: u128,
}
impl Card {
    fn price(&self) -> Result<Price> {
        Ok(Price {
            storage: micros(&self.storage)?,
            egress: micros(&self.egress)?,
            read: micros(&self.read)?,
            limit: micros(&self.limit)? * 1000,
        })
    }
}

fn micros(value: &str) -> Result<u128> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    ensure!(
        (1..=7).contains(&whole.len())
            && (whole == "0" || !whole.starts_with('0'))
            && whole.bytes().all(|b| b.is_ascii_digit())
            && !value.ends_with('.')
            && fraction.len() <= 6
            && fraction.bytes().all(|b| b.is_ascii_digit()),
        "Invalid USD rate"
    );
    Ok(whole.parse::<u128>()? * 1_000_000 + format!("{fraction:0<6}").parse::<u128>()?)
}

fn money(amount: u128) -> String {
    const NANO: u128 = 1_000_000_000;
    format!("{}.{:09}", amount / NANO, amount % NANO)
}

fn period() -> String {
    chrono::Utc::now().format("%Y-%m").to_string()
}

fn card(db: &Connection) -> Result<Option<Card>> {
    let raw: Option<String> = db
        .query_row("SELECT card FROM pull_rates WHERE id=1", [], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
}

fn status(v: &Vault) -> Result<Value> {
    let db = v.db.unchecked_transaction()?;
    let period = period();
    let rates = card(&db)?;
    let mut spent = 0_u128;
    let mut usage = vec![];
    let mut stmt = db.prepare(
        "SELECT category,calls,requested,charged FROM pull_usage WHERE period=? ORDER BY category",
    )?;
    let mut rows = stmt.query([&period])?;
    while let Some(row) = rows.next()? {
        let charged = u128::from(row.get::<_, u64>(3)?);
        spent += charged;
        usage.push(
            json!({"category":row.get::<_,String>(0)?,"operations":row.get::<_,u64>(1)?,
            "requestedBytes":row.get::<_,u64>(2)?,"reservedUsd":money(charged)}),
        );
    }
    let remaining = rates
        .as_ref()
        .map(Card::price)
        .transpose()?
        .map(|p| money(p.limit.saturating_sub(spent)));
    Ok(
        json!({"periodUTC":period,"rates":rates,"reservedUsd":money(spent),"remainingUsd":remaining,"usage":usage}),
    )
}

#[derive(Default)]
struct Estimate {
    calls: u64,
    bytes: u64,
    egress: u128,
    reads: u128,
}

impl Estimate {
    // At most 7 whole and 6 fractional digits per rate. With a checked u64
    // volume and call count, even the largest total fits in 128 bits.
    fn add(&mut self, p: &Price, size: u64, n: u64) -> Result<()> {
        self.calls = self.calls.checked_add(n).context(OVERFLOW)?;
        self.bytes = self
            .bytes
            .checked_add(size.checked_mul(n).context(OVERFLOW)?)
            .context(OVERFLOW)?;
        self.egress += (u128::from(size) * p.egress).div_ceil(1_000_000) * u128::from(n);
        self.reads += u128::from(n) * p.read;
        Ok(())
    }

    fn package(p: &Price, len: u64, checks: u64, sizes: &[u64], block: u64) -> Result<Self> {
        let mut estimate = Self::default();
        estimate.add(p, 0, checks)?;
        estimate.add(p, len, checks)?;
        for &size in sizes {
            estimate.add(p, 0, 1)?;
            estimate.add(p, block, size / block)?;
            if size % block != 0 {
                estimate.add(p, size % block, 1)?;
            }
        }
        Ok(estimate)
    }
}

pub fn quote(v: &Vault, len: u64, checks: u64, sizes: &[u64], block: u64) -> Result<Value> {
    let db = v.db.unchecked_transaction()?;
    let Some(rates) = card(&db)? else {
        return Ok(Value::Null);
    };
    let p = rates.price()?;
    let e = Estimate::package(&p, len, checks, sizes, block)?;
    let period = period();
    let spent = spent(&db, &period)?;
    let total = e.egress + e.reads;
    Ok(
        json!({"periodUTC":period,"estimatedUsd":money(total),"withinLimit":p.limit>0 && spent+total<=p.limit,
        "availableBeforeUsd":money(p.limit.saturating_sub(spent))}),
    )
}

fn spent(db: &Connection, period: &str) -> Result<u128> {
    Ok(u128::from(db.query_row(
        "SELECT coalesce(sum(charged),0) FROM pull_usage WHERE period=?",
        [period],
        |row| row.get::<_, u64>(0),
    )?))
}

pub fn reserve(v: &Vault, category: &str, bytes: u64) -> Result<()> {
    let db = v.transaction()?;
    let Some(rates) = card(&db)? else {
        return Ok(());
    };
    let p = rates.price()?;
    let period = period();
    let mut e = Estimate::default();
    e.add(&p, bytes, 1)?;
    let charge = e.egress + e.reads;
    ensure!(
        p.limit > 0 && spent(&db, &period)? + charge <= p.limit,
        "Monthly pull limit exceeded"
    );
    ensure!(db.execute("INSERT INTO pull_usage VALUES(?,?,1,?,?)
        ON CONFLICT(period,category) DO UPDATE SET calls=calls+1,requested=requested+excluded.requested,
        charged=charged+excluded.charged WHERE requested<=9223372036854775807-excluded.requested
        AND calls<9223372036854775807",params![period,category,bytes,i64::try_from(charge)?])?==1,
        "Monthly usage exceeds supported range");
    db.commit()?;
    Ok(())
}

pub fn run(v: &Vault, action: &Costs) -> Result<Value> {
    match action {
        Costs::Status => status(v),
        Costs::Set { rates } => {
            let rates: Card = serde_json::from_slice(&fs::read(rates)?)?;
            rates.price()?;
            let db = v.transaction()?;
            db.execute(
                "INSERT OR REPLACE INTO pull_rates VALUES(1,?)",
                [serde_json::to_string(&rates)?],
            )?;
            audit(&db, "operator", "pull-rates", &json!(rates))?;
            db.commit()?;
            status(v)
        }
        Costs::Forecast {
            manifest,
            rates,
            months,
            copies,
            downloads,
            part_bytes,
        } => {
            let rates: Card = serde_json::from_slice(&fs::read(rates)?)?;
            let p = rates.price()?;
            let raw = files::read_list(manifest)?;
            let package = Package::decode(&raw)?;
            let len = raw.len() as u64;
            let sizes = package
                .files()
                .map(|(_, f)| f.get("size").parse::<u64>())
                .collect::<Result<Vec<_>, _>>()?;
            let e = Estimate::package(&p, len, 2, &sizes, *part_bytes)?;
            let stored = package
                .bytes
                .checked_add(len)
                .and_then(|n| n.checked_mul(*copies))
                .context(OVERFLOW)?;
            let volume = e.bytes.checked_mul(*downloads).context(OVERFLOW)?;
            let calls = e.calls.checked_mul(*downloads).context(OVERFLOW)?;
            let storage = (u128::from(stored) * u128::from(*months))
                .checked_mul(p.storage)
                .context(OVERFLOW)?
                .div_ceil(1_000_000);
            let pull = e.egress + e.reads;
            let n = u128::from(*downloads);
            Ok(
                json!({"revision":package.revision,"rates":rates,"months":months,"copies":copies,"fullDownloads":downloads,
                "partBytes":part_bytes,"storedBytes":stored,"readOperations":calls,"downloadBytes":volume,
                "storageUsd":money(storage),"egressUsd":money(e.egress*n),"readsUsd":money(e.reads*n),
                "onePullUsd":money(pull),"totalUsd":money(storage+pull*n)}),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Arc, Barrier},
        thread,
    };

    #[test]
    fn concurrent_reservations_cannot_overspend() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("private");
        let v = Vault::open(&root)?;
        let rate_file = tmp.path().join("card.json");
        fs::write(
            &rate_file,
            serde_json::to_vec(&json!({
                "readUsdPer1000":"1","monthlyPullLimitUsd":"0.003",
                "storageUsdPerGBMonth":"0","egressUsdPerGB":"0"
            }))?,
        )?;
        run(&v, &Costs::Set { rates: rate_file })?;
        let barrier = Arc::new(Barrier::new(12));
        let clients = (0..12)
            .map(|_| Vault::open(&root))
            .collect::<Result<Vec<_>>>()?;
        let workers: Vec<_> = clients
            .into_iter()
            .map(|client| {
                let signal = Arc::clone(&barrier);
                thread::spawn(move || {
                    signal.wait();
                    reserve(&client, "stat", 0)
                })
            })
            .collect();
        let mut accepted = 0;
        for worker in workers {
            match worker.join().expect("reservation worker panicked") {
                Ok(()) => accepted += 1,
                Err(err) => assert_eq!(err.to_string(), "Monthly pull limit exceeded"),
            }
        }
        assert_eq!(accepted, 3);
        assert_eq!(status(&v)?["remainingUsd"], "0.000000000");
        assert_eq!(status(&v)?["usage"][0]["operations"], 3);
        Ok(())
    }
}
