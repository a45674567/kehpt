//! Immutable, private variations. Scope each key to both image ID and
//! original bytes. The active edit is changed only by the normal Save route.
use crate::{
    retouch::{self, backdrop, gradient},
    storage::{meta, set_meta},
};
use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Value};
use uuid::Uuid;

pub struct Shelf(String);
impl Shelf {
    pub fn new(id: i64, digest: &str) -> Self {
        Self(format!("snapshot:v1:{id}:{digest}:"))
    }
    pub fn list(&self, db: &Connection) -> Result<Vec<Value>> {
        let mut query=db.prepare("SELECT key,json_extract(value,'$.name') FROM project_meta WHERE key GLOB ? ORDER BY rowid DESC")?;
        let rows = query.query_map([format!("{}*", self.0)], |r| {
            let key: String = r.get(0)?;
            let name: String = r.get(1)?;
            Ok(json!({"id":key[self.0.len()..],"name":name}))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    fn key(&self, token: &Value) -> Result<String> {
        let id = Uuid::parse_str(token.as_str().context("Select a snapshot")?)?;
        Ok(format!("{}{}", self.0, id.simple()))
    }
    pub fn load(&self, db: &Connection, token: &Value) -> Result<Value> {
        let data = meta(db, &self.key(token)?)?;
        ensure!(!data.is_null(), "Snapshot unavailable. Reopen the editor.");
        Ok(
            json!({"settings":super::validate(&data["settings"])?,"spots":retouch::read(&data)?,
            "backdrop":backdrop::read(&data)?,"gradients":gradient::read(&data)?}),
        )
    }
    // Called in an IMMEDIATE transaction shared with the edit revision check.
    pub fn add(&self, db: &Connection, name: &Value, mut recipe: Value) -> Result<String> {
        let name = name.as_str().context("Name the snapshot")?.trim();
        ensure!(
            (1..=48).contains(&name.chars().count()) && !name.chars().any(char::is_control),
            "Enter a name of 1 to 48 characters"
        );
        let entries = self.list(db)?;
        ensure!(
            entries.len() < 12,
            "Remove a snapshot before adding another"
        );
        ensure!(
            !entries.iter().any(|s| s["name"]
                .as_str()
                .is_some_and(|v| v.to_lowercase() == name.to_lowercase())),
            "Choose another snapshot name"
        );
        recipe["name"] = json!(name);
        let token = Uuid::new_v4().simple().to_string();
        set_meta(db, &self.key(&json!(token))?, &recipe)?;
        Ok(token)
    }
    pub fn remove(&self, db: &Connection, token: &Value) -> Result<()> {
        ensure!(
            db.execute("DELETE FROM project_meta WHERE key=?", [self.key(token)?])? == 1,
            "Snapshot unavailable. Reopen the editor."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshots_are_distinct_from_active_edits_and_bound_to_the_original() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("CREATE TABLE project_meta (key TEXT PRIMARY KEY,value TEXT)")?;
        let a = Shelf::new(1, "aaa");
        let data =
            json!({"settings":super::super::defaults(),"spots":[],"gradients":[],"backdrop":null});
        let token = json!(a.add(&db, &json!("Dusk"), data.clone())?);
        assert_eq!(a.load(&db, &token)?, data);
        assert!(a.add(&db, &json!(" dusk "), data.clone()).is_err());
        for other in [Shelf::new(2, "aaa"), Shelf::new(1, "bbb")] {
            assert!(other.list(&db)?.is_empty());
            assert!(other.load(&db, &token).is_err());
            assert!(other.remove(&db, &token).is_err());
        }
        for i in 1..12 {
            a.add(&db, &json!(i.to_string()), data.clone())?;
        }
        assert!(a.add(&db, &json!("last"), data).is_err());
        assert!(meta(&db, &super::super::key(1))?.is_null());
        a.remove(&db, &token)?;
        assert!(a.load(&db, &token).is_err());
        assert_eq!(a.list(&db)?.len(), 11);
        Ok(())
    }
}
