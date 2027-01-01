//! Local checkpoints for JPEG batches, proof galleries and client returns.
//! Never publish a cache directory or follow input paths from a checkpoint.
//! Resume checks the full project and uses a new staging directory.
use super::*;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

#[derive(clap::Args)]
pub(in crate::project) struct Options {
    folder: PathBuf,
    /// Remove a reviewed local checkpoint without touching any delivered files.
    #[arg(long)]
    discard: Option<String>,
}

fn cache_root() -> Result<PathBuf> {
    // Resolve profile aliases (especially /var on macOS) before checking
    // every component of our own private cache for symlinks.
    let profile = root(home()?.parent().context("Missing home directory")?)?;
    within(&profile, &profile.join(".kehpt/export-queue"))
}

pub(super) fn check_destination(out: &Path) -> Result<()> {
    let private = cache_root()?;
    ensure!(
        !out.starts_with(&private) && !private.starts_with(out),
        "Choose a destination outside the saved batch folder"
    );
    Ok(())
}

fn folder(dir: &Path) -> Result<PathBuf> {
    let base = cache_root()?;
    let key = hash(utf(dir)?.as_bytes());
    within(&base, &base.join(key))
}

fn location(dir: &Path, plan: &str) -> Result<PathBuf> {
    ensure!(valid(plan), "Invalid saved batch identifier");
    let path = folder(dir)?;
    within(&path, &path.join(format!("{plan}.sqlite")))
}

pub(super) fn valid(plan: &str) -> bool {
    plan.len() == 64
        && plan
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(super) fn identity(plan: &str, records: &[Value]) -> Result<String> {
    let engine = digest(&std::env::current_exe()?)?;
    let decoder = if records
        .iter()
        .any(|r| photo::raw_photo(Path::new(text(&r["path"]))))
    {
        Some(digest(&photo::raw_library_path()?)?)
    } else {
        None
    };
    Ok(hash(&serde_json::to_vec(&(
        "kehpt.batch/1",
        plan,
        engine,
        decoder,
    ))?))
}

fn connect(path: &Path, write: bool) -> Result<Connection> {
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Saved batch unavailable"
    );
    // SQLite must be able to roll back an interrupted frame transaction
    // before listing or checking a batch after an unexpected shutdown.
    let access = if write || path.with_extension("sqlite-journal").is_file() {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, access | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    db.pragma_update(None, "trusted_schema", false)?;
    Ok(db)
}

pub(super) enum Selection {
    Versions(Vec<Value>),
    Returns(ReturnBatch),
}

pub(super) struct Saved {
    pub edge: Option<u32>,
    pub proof_title: Option<String>,
    pub selection: Selection,
}

pub(super) struct Batch {
    format: i64,
    db: Connection,
    file: PathBuf,
    plan: String,
}

impl Batch {
    fn open(dir: &Path, plan: &str, write: bool) -> Result<Self> {
        let file = location(dir, plan)?;
        let db = connect(&file, write)?;
        let format = db
            .query_row(
                "SELECT format FROM batch WHERE plan=?1 AND project=?2",
                params![plan, utf(dir)?],
                |r| r.get(0),
            )
            .context("Unrecognised saved batch")?;
        ensure!(matches!(format, 1..=3), "Unsupported saved batch format");
        Ok(Self {
            format,
            db,
            file,
            plan: plan.into(),
        })
    }

    pub(super) fn begin(
        dir: &Path,
        plan: &str,
        out: &Path,
        edge: Option<u32>,
        proof_title: Option<&str>,
        records: &[Value],
        returned: Option<ReturnBatch>,
    ) -> Result<Self> {
        let file = location(dir, plan)?;
        if !file.try_exists()? {
            let parent = folder(dir)?;
            fs::create_dir_all(&parent)?;
            let tmp = tempfile::NamedTempFile::new_in(&parent)?.into_temp_path();
            let db = connect(&tmp, true)?;
            db.execute_batch(
                "CREATE TABLE batch(
                    format INTEGER, plan TEXT PRIMARY KEY, project TEXT,
                    output TEXT, edge INTEGER, total INTEGER, selection BLOB, proof_title TEXT
                );
                CREATE TABLE frames(
                    id INTEGER PRIMARY KEY, fingerprint TEXT NOT NULL, jpeg BLOB NOT NULL
                );",
            )?;
            let (format, data) = if let Some(batch) = returned {
                // Save numbered client choices only. Re-read private proof
                // records and resolve any moves on every check and write.
                (3, serde_json::to_vec(&batch)?)
            } else {
                let selection: Vec<_> = records
                    .iter()
                    .map(|r| json!({"path":r["path"],"id":r["id"]}))
                    .collect();
                (2, serde_json::to_vec(&selection)?)
            };
            ensure!(
                data.len() <= 64 << 20,
                "Too many versions to save for resume"
            );
            db.execute(
                "INSERT INTO batch VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    format,
                    plan,
                    utf(dir)?,
                    utf(out)?,
                    edge,
                    records.len(),
                    data,
                    proof_title
                ],
            )?;
            drop(db);
            publish_new(tmp, &file)?;
        }
        Self::open(dir, plan, true)
    }

    fn proof_title(&self) -> Result<Option<String>> {
        // Older JPEG checkpoints can still be listed and discarded after an upgrade.
        if self.format == 1 {
            return Ok(None);
        }
        Ok(self.db.query_row(
            "SELECT proof_title FROM batch WHERE plan=? AND
             (proof_title IS NULL OR length(CAST(proof_title AS BLOB)) <= 480)",
            [&self.plan],
            |r| r.get(0),
        )?)
    }

    pub(super) fn resume(dir: &Path, plan: &str, out: &Path) -> Result<Saved> {
        let job =
            Self::open(dir, plan, false).context("This saved batch is no longer available")?;
        let (output, edge, data): (String, Option<u32>, Vec<u8>) = job.db.query_row(
            "SELECT output,edge,selection FROM batch WHERE plan=? AND length(selection)<=67108864",
            [plan],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        ensure!(
            Path::new(&output) == out,
            "Choose the saved batch destination"
        );
        ensure!(
            edge.is_none_or(|v| (320..=16384).contains(&v)),
            "Invalid saved JPEG size"
        );
        let proof_title = job.proof_title()?;
        let selection = if job.format == 3 {
            ensure!(
                proof_title.is_none(),
                "A client return cannot create a gallery"
            );
            Selection::Returns(serde_json::from_slice(&data)?)
        } else {
            Selection::Versions(serde_json::from_slice(&data)?)
        };
        Ok(Saved {
            edge,
            proof_title,
            selection,
        })
    }

    fn summary(&self) -> Result<Value> {
        let (output, edge, count): (String, Option<u32>, usize) = self.db.query_row(
            "SELECT output,edge,total FROM batch WHERE plan=?",
            [&self.plan],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(json!({
            "plan": self.plan, "output": output, "edge": edge, "count": count,
            "proof_title": self.proof_title()?, "cached": self.count()?,
            "client_return": self.format == 3,
            "bytes": self.file.metadata()?.len()
        }))
    }

    fn count(&self) -> Result<usize> {
        Ok(self
            .db
            .query_row("SELECT COUNT(*) FROM frames", [], |r| r.get(0))?)
    }

    pub(super) fn available(dir: &Path, plan: &str) -> Result<usize> {
        if !location(dir, plan)?.try_exists()? {
            return Ok(0);
        }
        Self::open(dir, plan, false)?.count()
    }

    fn fingerprint(&self, id: usize, bytes: &[u8]) -> String {
        let mut sha = Sha256::new();
        sha.update(self.plan.as_bytes());
        sha.update((id as u64).to_le_bytes());
        sha.update(bytes);
        format!("{:x}", sha.finalize())
    }

    pub(super) fn reuse(&self, id: usize) -> Result<Option<Vec<u8>>> {
        let cached: Option<(String, Vec<u8>)> = self
            .db
            .query_row(
                "SELECT fingerprint,jpeg FROM frames
             WHERE id=? AND length(fingerprint)=64 AND length(jpeg) BETWEEN 1 AND 1000000000",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(cached
            .and_then(|(stamp, bytes)| (stamp == self.fingerprint(id, &bytes)).then_some(bytes)))
    }

    pub(super) fn save(&self, id: usize, bytes: &[u8]) -> Result<()> {
        // One transaction per photo. A power loss cannot promote a partial JPEG.
        self.db
            .execute(
                "INSERT OR REPLACE INTO frames VALUES (?1,?2,?3)",
                params![id, self.fingerprint(id, bytes), bytes],
            )
            .context("Could not save this JPEG for resume. Check free space on your computer.")?;
        Ok(())
    }

    pub(super) fn discard(self) -> Result<()> {
        drop(self.db);
        ensure!(!self.file.is_symlink(), "Unsafe saved batch location");
        fs::remove_file(self.file)?;
        Ok(())
    }
}

pub(in crate::project) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let _guard = if let Some(plan) = opt.discard.as_deref() {
        ensure!(valid(plan), "Invalid saved batch identifier");
        let guard = lock(&dir)?;
        Batch::open(&dir, plan, false)?.discard()?;
        Some(guard)
    } else {
        None
    };
    let parent = folder(&dir)?;
    let mut jobs = Vec::new();
    let mut unreadable = 0;
    if parent.try_exists()? {
        for entry in fs::read_dir(&parent)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(plan) = name
                .to_str()
                .and_then(|s| s.strip_suffix(".sqlite"))
                .filter(|s| valid(s))
            else {
                continue;
            };
            match Batch::open(&dir, plan, false).and_then(|job| job.summary()) {
                Ok(info) => jobs.push(info),
                Err(_) => unreadable += 1,
            }
        }
    }
    jobs.sort_by(|a, b| text(&a["output"]).cmp(text(&b["output"])));
    Ok(json!({"jobs":jobs,"unreadable":unreadable}))
}
