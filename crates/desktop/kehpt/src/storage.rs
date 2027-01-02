use anyhow::{bail, ensure, Context, Result};
use rusqlite::{types::ValueRef, Connection, OptionalExtension, Params};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

pub fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .context("No home directory")?,
    )
    .join(".kehpt"))
}
pub fn absolute(path: &Path) -> Result<PathBuf> {
    // UNC prefixes from Windows canonicalize are not portable to legacy databases.
    let p = path
        .canonicalize()
        .with_context(|| format!("Cannot locate {}", path.display()))?;
    #[cfg(windows)]
    if let Some(s) = p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if !s.starts_with("UNC") {
            return Ok(PathBuf::from(s));
        }
    }
    Ok(p)
}
pub fn root(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_dir(), "Expected a folder: {}", path.display());
    absolute(path)
}
pub fn within(dir: &Path, p: &Path) -> Result<PathBuf> {
    let relative = p.strip_prefix(dir).context("File outside project")?;
    ensure!(!relative.as_os_str().is_empty(), "Expected a file path");
    let mut out = dir.to_path_buf();
    for cmp in relative.components() {
        ensure!(
            matches!(cmp, Component::Normal(_)),
            "Invalid path component"
        );
        out.push(cmp);
        #[cfg(not(windows))]
        ensure!(!out.is_symlink(), "Refusing symlink {}", out.display());
        #[cfg(windows)]
        {
            // Directory junctions redirect project writes even though they
            // are not classified as symbolic links by std::fs.
            use std::os::windows::fs::MetadataExt;
            match out.symlink_metadata() {
                Ok(m) => ensure!(
                    m.file_attributes() & 0x400 == 0,
                    "Refusing a redirected project path {}",
                    out.display()
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(out)
}
pub fn destination(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        ensure!(!path.is_symlink(), "Refusing symlink");
        return root(path);
    }
    ensure!(!path.is_symlink(), "Refusing symlink");
    let name = path.file_name().context("Invalid destination name")?;
    let parent = path.parent().context("Invalid parent")?;
    let base = if parent.as_os_str().is_empty() {
        root(Path::new("."))?
    } else {
        destination(parent)?
    };
    Ok(base.join(name))
}
pub fn walk_files(walk: walkdir::WalkDir) -> impl Iterator<Item = Result<PathBuf>> {
    walk.follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|entry| match entry {
            Ok(e) if e.file_type().is_file() => Some(Ok(e.into_path())),
            Ok(_) => None,
            Err(e) => Some(Err(e.into())),
        })
}
pub fn walk(path: &Path) -> Result<Vec<PathBuf>> {
    let mut out = walk_files(walkdir::WalkDir::new(path)).collect::<Result<Vec<_>>>()?;
    out.sort();
    Ok(out)
}
pub fn utf(p: &Path) -> Result<&str> {
    p.to_str().context("Expected a UTF-8 path")
}
pub fn file_name(p: &Path) -> Result<&str> {
    p.file_name()
        .and_then(|s| s.to_str())
        .context("Expected a UTF-8 filename")
}
pub fn stamp(p: &Path) -> Result<(u64, i64)> {
    let m = p.metadata()?;
    Ok((
        m.len(),
        m.modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
            .try_into()?,
    ))
}
// Disposable preview identity only. A replacement can have the same size
// and modification time. Keep portable stamps and delivery hashes unchanged.
pub fn preview_identity(path: &Path) -> Result<[u64; 4]> {
    let info = path.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok([
            info.dev(),
            info.ino(),
            info.ctime() as u64,
            info.ctime_nsec() as u64,
        ])
    }
    #[cfg(not(unix))]
    {
        let created = info
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        Ok([
            created.map_or(0, |t| t.as_secs()),
            created.map_or(0, |t| u64::from(t.subsec_nanos())),
            0,
            0,
        ])
    }
}

pub fn digest(p: &Path) -> Result<String> {
    digest_reader(File::open(p)?)
}
pub fn digest_reader(f: impl Read) -> Result<String> {
    digest_with_progress(f, |_| Ok(()))
}
pub fn digest_with_progress(
    mut f: impl Read,
    mut progress: impl FnMut(usize) -> Result<()>,
) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        progress(n)?;
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn stage(path: &Path, data: &[u8]) -> Result<NamedTempFile> {
    ensure!(!path.is_symlink(), "Refusing symlink");
    let mut stage = NamedTempFile::new_in(path.parent().context("Missing parent folder")?)?;
    stage.write_all(data)?;
    stage.as_file().sync_all()?;
    Ok(stage)
}
pub fn atomic(path: &Path, data: &[u8], replace: bool) -> Result<()> {
    let stage = stage(path, data)?;
    if replace {
        stage.persist(path)?;
    } else {
        publish_new(stage.into_temp_path(), path)?;
    }
    Ok(())
}
pub fn write_json(path: &Path, data: &Value, replace: bool) -> Result<()> {
    atomic(path, &serde_json::to_vec_pretty(data)?, replace)
}
pub fn read_json(path: &Path, limit: u64) -> Result<Value> {
    ensure!(
        path.is_file() && !path.is_symlink() && path.metadata()?.len() <= limit,
        "Missing or invalid file {}",
        path.display()
    );
    // Many small edit files are read on open and resume. Passing an
    // unbuffered File to serde_json makes one system call per byte.
    let input = std::io::BufReader::new(File::open(path)?.take(limit + 1));
    Ok(serde_json::from_reader(input)?)
}
pub fn copy_verified(src: &Path, target: &Path, hash: &str) -> Result<bool> {
    ensure!(
        src.is_file() && !src.is_symlink() && !target.is_symlink(),
        "Unsafe transfer path"
    );
    if target.try_exists()? {
        ensure!(
            target.is_file() && digest(target)? == hash && digest(src)? == hash,
            "Destination already exists with different bytes: {}",
            target.display()
        );
        return Ok(false);
    }
    let dir = target.parent().context("Missing parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    std::io::copy(&mut File::open(src)?, &mut tmp)?;
    tmp.as_file().sync_all()?;
    ensure!(
        digest(tmp.path())? == hash && digest(src)? == hash,
        "SHA-256 mismatch copying {}",
        src.display()
    );
    publish_new(tmp.into_temp_path(), target)?;
    ensure!(digest(target)? == hash, "Destination verification failed");
    Ok(true)
}
pub fn unique(path: &Path, hash: &str) -> Result<PathBuf> {
    unique_if(path, hash, |_| Ok(true))
}
pub fn unique_if(
    path: &Path,
    hash: &str,
    mut accepts: impl FnMut(&Path) -> Result<bool>,
) -> Result<PathBuf> {
    for i in 0..100000 {
        let p = if i == 0 {
            path.to_owned()
        } else {
            let mut s = path
                .file_stem()
                .context("Expected filename")?
                .to_os_string();
            s.push(format!("_{i}"));
            if let Some(e) = path.extension() {
                s.push(".");
                s.push(e)
            }
            path.with_file_name(s)
        };
        ensure!(!p.is_symlink(), "Unsafe destination");
        if (!p.try_exists()? || (p.is_file() && digest(&p)? == hash)) && accepts(&p)? {
            return Ok(p);
        }
    }
    bail!("Too many destination collisions")
}
pub fn database_path(dir: &Path, library: bool) -> Result<PathBuf> {
    let file = if library {
        "catalog.sqlite3"
    } else {
        ".kehpt.db"
    };
    let path = within(dir, &dir.join(file))?;
    for suffix in ["-wal", "-shm", "-journal"] {
        within(dir, &dir.join(format!("{file}{suffix}")))?;
    }
    Ok(path)
}
pub fn db(dir: &Path, library: bool, create: bool) -> Result<Connection> {
    let path = database_path(dir, library)?;
    ensure!(
        path.is_file() || create,
        "Project database missing. Run cull first"
    );
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(15))?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;",
    )?;
    db.execute_batch(if library {
        include_str!("catalog.sql")
    } else {
        include_str!("project.sql")
    })?;
    if !library
        && !db
            .prepare("SELECT 1 FROM pragma_table_info('scores') WHERE name='taste_score'")?
            .exists([])?
    {
        db.execute("ALTER TABLE scores ADD COLUMN taste_score REAL", [])?;
    }
    Ok(db)
}
pub fn rows(db: &Connection, sql: &str, args: impl Params) -> Result<Vec<Value>> {
    statement_rows(&mut db.prepare(sql)?, args)
}
pub fn statement_rows(st: &mut rusqlite::Statement<'_>, args: impl Params) -> Result<Vec<Value>> {
    let cols = st
        .column_names()
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let out = st
        .query_map(args, |row| {
            let mut data = json!({});
            for (i, col) in cols.iter().enumerate() {
                data[col] = match row.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(n) => json!(n),
                    ValueRef::Text(s) => json!(String::from_utf8_lossy(s)),
                    ValueRef::Blob(_) => Value::Null,
                };
            }
            Ok(data)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}
pub fn meta(db: &Connection, key: &str) -> Result<Value> {
    let s: Option<String> = db
        .prepare_cached("SELECT value FROM project_meta WHERE key=?")?
        .query_row([key], |r| r.get(0))
        .optional()?;
    Ok(serde_json::from_str(s.as_deref().unwrap_or("null"))?)
}
pub fn set_meta(db: &Connection, key: &str, v: &Value) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO project_meta(key,value) VALUES(?,?)")?
        .execute([key, &v.to_string()])?;
    Ok(())
}
pub fn selections(db: &Connection) -> Result<Vec<Value>> {
    rows(
        db,
        "SELECT i.*,s.*,sel.*,g.group_id,j.id AS jpeg_id,j.filename AS paired_jpeg
        FROM images i
        LEFT JOIN raw_jpeg_pairs p ON p.raw_id=i.id
        LEFT JOIN images j ON j.id=p.jpeg_id
        JOIN scores s ON i.id=s.image_id
        JOIN selections sel ON i.id=sel.image_id
        LEFT JOIN groups g ON i.id=g.image_id
        ORDER BY sel.selected DESC,s.composite DESC,i.id",
        [],
    )
}
pub fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}
pub fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn maybe(v: &Value) -> bool {
    int(&v["selected"]) == 0
        && text(&v["colour_label"]) == "yellow"
        && text(&v["pick_flag"]).is_empty()
        && int(&v["human_override"]) == 0
}

// Some card, external and network filesystems do not support an exclusive
// rename or hard links. Keep the staged copy until the new file verifies.
fn exclusive_copy(source: &Path, target: &Path) -> Result<()> {
    let mut input = File::open(source)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(input.metadata()?.permissions().mode() & 0o777);
    }
    let mut output = options.open(target)?;
    let result = (|| -> Result<()> {
        std::io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        ensure!(
            !target.is_symlink() && digest(target)? == digest(source)?,
            "Destination verification failed"
        );
        Ok(())
    })();
    // Never remove a pre-existing path or a replacement on failure.
    #[cfg(unix)]
    if result.is_err() {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (output.metadata(), target.symlink_metadata()) {
            if a.dev() == b.dev() && a.ino() == b.ino() && b.is_file() {
                let _ = fs::remove_file(target);
            }
        }
    }
    result
}

fn unsupported_rename(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::Unsupported
        || (cfg!(target_os = "macos") && matches!(error.raw_os_error(), Some(45 | 102)))
}

pub fn publish_new(temp: tempfile::TempPath, target: &Path) -> Result<()> {
    match temp.persist_noclobber(target) {
        Ok(()) => Ok(()),
        Err(failure) if unsupported_rename(&failure.error) => exclusive_copy(&failure.path, target),
        Err(failure) => Err(failure.error.into()),
    }
    .with_context(|| {
        format!(
            "Cannot create {}. Check free space, permissions and whether a file already exists",
            target.display()
        )
    })
}

#[cfg(test)]
mod publish_tests {
    use super::*;
    #[test]
    fn unsupported_volume_uses_verified_exclusive_creation() -> Result<()> {
        assert!(unsupported_rename(&std::io::ErrorKind::Unsupported.into()));
        #[cfg(target_os = "macos")]
        assert!(unsupported_rename(&std::io::Error::from_raw_os_error(45)));
        for kind in [
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::AlreadyExists,
        ] {
            assert!(!unsupported_rename(&kind.into()));
        }
        let folder = tempfile::tempdir()?;
        let out = folder.path().join("original.nef");
        let bytes = vec![0x5a; 1_100_001];
        let staged = stage(&out, &bytes)?;
        exclusive_copy(staged.path(), &out)?;
        assert_eq!(fs::read(&out)?, bytes);
        let other = stage(&out, b"different")?;
        assert!(exclusive_copy(other.path(), &out).is_err());
        assert!(publish_new(other.into_temp_path(), &out).is_err());
        assert_eq!(fs::read(&out)?, bytes);
        #[cfg(unix)]
        {
            let link = folder.path().join("alias");
            std::os::unix::fs::symlink(&out, &link)?;
            assert!(exclusive_copy(staged.path(), &link).is_err());
        }
        Ok(())
    }
}
