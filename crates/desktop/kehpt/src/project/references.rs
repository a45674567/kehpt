//! Referenced projects keep ordinary Kehpt sidecars under virtual Root-N paths.
//! The portable index contains no authority to access an external directory.
//! Each project location and exact index needs a local, reviewed root mapping.
use super::*;
use std::collections::BTreeMap;

pub(super) const FORMAT: &str = "kehpt.project/2";
const INDEX: &str = ".kehpt/references";
const LIMIT: u64 = 256 << 20;
type Roots = BTreeMap<i64, PathBuf>;

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Map {
    files: BTreeMap<String, Source>,
    #[serde(skip)]
    roots: Roots,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    root: i64,
    relative: String,
    sha256: String,
    id: String,
}

fn validate_relative(path: &str) -> Result<()> {
    ensure!(
        !path.contains([':', '\\', '\0'])
            && path
                .split('/')
                .all(|s| !s.is_empty() && !s.starts_with('.') && !s.ends_with([' ', '.'])),
        "Unsafe referenced path"
    );
    Ok(())
}

// Check both lexical and resolved containment. A junction can lead outside
// the drive even when the leaf itself looks like an ordinary file.
fn resolve(base: &Path, rel: &str) -> Result<PathBuf> {
    validate_relative(rel)?;
    let path = within(base, &base.join(rel))?;
    ensure!(
        path.is_file() && absolute(&path)? == path,
        "Original unavailable or redirected"
    );
    Ok(path)
}

fn binding(dir: &Path, fingerprint: &str) -> Result<PathBuf> {
    let key = hash(&serde_json::to_vec(&(dir, fingerprint))?);
    let base = home()?;
    ensure!(!base.is_symlink(), "Invalid local settings folder");
    within(
        &base,
        &base.join("reference-roots").join(format!("{key}.json")),
    )
}

fn separate(dir: &Path, base: &Path) -> Result<()> {
    let cache = destination(&home()?)?;
    ensure!(
        base.is_absolute()
            && !dir.starts_with(base)
            && !base.starts_with(dir)
            && !cache.starts_with(base),
        "Keep the project and Kehpt cache outside referenced folders"
    );
    Ok(())
}

// The absence of the index directory alone cannot identify a local project.
// A lost directory must never turn the virtual paths into local originals or
// remove the restrictions on destinations inside an approved source root.
fn checkpoint(dir: &Path) -> Result<Value> {
    let path = within(dir, &dir.join(".kehpt/project.json"))?;
    let meta = if path.try_exists()? {
        record::read(&path)?
    } else {
        Value::Null
    };
    let indexed = within(dir, &dir.join(INDEX))?.try_exists()?;
    if indexed {
        ensure!(
            meta["format"] == FORMAT && meta["storage"] == "referenced",
            "Invalid reference checkpoint"
        );
    } else {
        ensure!(
            meta["format"] != FORMAT
                && meta["storage"] != "referenced"
                && meta["references"].is_null()
                && meta["inventory"]["references"].is_null(),
            "Missing referenced project index. Restore the project metadata from backup."
        );
    }
    Ok(meta)
}

impl Map {
    pub(super) fn add(
        &mut self,
        dir: &Path,
        photo: &classic::Photo,
        roots: &Roots,
        sha: &str,
    ) -> Result<()> {
        let id = photo.root_id;
        let source = roots.get(&id).context("Missing Lightroom root")?;
        let base = root(source)?;
        separate(dir, &base)?;
        let rel = relative(photo.path.strip_prefix(source)?)?;
        let name = relative(&photo.target)?;
        ensure!(
            name == format!("Root-{id}/{rel}") && resolve(&base, &rel)? == absolute(&photo.path)?,
            "Ambiguous photo location"
        );
        let entry = Source {
            root: id,
            relative: rel,
            sha256: sha.to_owned(),
            id: hash(&serde_json::to_vec(&(&name, sha))?),
        };
        ensure!(
            self.files.insert(name, entry).is_none(),
            "Duplicate referenced photo"
        );
        self.roots.insert(id, base);
        Ok(())
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() as u64 <= LIMIT,
            "Reference index exceeds 256 MiB"
        );
        Ok(bytes)
    }

    pub(super) fn preserves(&self, previous: &Self) -> bool {
        previous
            .files
            .iter()
            .all(|(name, old)| self.files.get(name).is_some_and(|entry| entry.id == old.id))
    }

    // Publish this immutable file before updating the project checkpoint.
    // On interruption the previous checkpoint still names a complete index.
    pub(super) fn install(&self, dir: &Path, bytes: &[u8]) -> Result<()> {
        let folder = within(dir, &dir.join(INDEX))?;
        fs::create_dir_all(&folder)?;
        let path = within(dir, &folder.join(format!("{}.json", hash(bytes))))?;
        if path.try_exists()? {
            ensure!(
                digest(&path)? == hash(bytes),
                "Reference index changed during resume"
            );
        } else {
            atomic(&path, bytes, false)?;
        }
        let local = binding(dir, &hash(bytes))?;
        fs::create_dir_all(local.parent().unwrap())?;
        atomic(&local, &serde_json::to_vec(&self.roots)?, true)
    }

    fn read_index(dir: &Path, meta: &Value) -> Result<Option<(String, Vec<u8>)>> {
        if meta["format"] != FORMAT {
            return Ok(None);
        }
        let key = text(&meta["references"]);
        ensure!(
            key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid reference checkpoint"
        );
        let path = within(dir, &dir.join(INDEX).join(format!("{key}.json")))?;
        ensure!(
            path.is_file() && path.metadata()?.len() <= LIMIT,
            "Invalid reference index"
        );
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
        let fingerprint = hash(&bytes);
        ensure!(
            meta["references"] == fingerprint && bytes.len() as u64 <= LIMIT,
            "Reference index changed"
        );
        Ok(Some((fingerprint, bytes)))
    }

    fn approved_roots(dir: &Path, fingerprint: &str) -> Result<Option<Roots>> {
        let local = binding(dir, fingerprint)?;
        if !local.try_exists()? {
            return Ok(None);
        }
        ensure!(
            local.is_file() && local.metadata()?.len() <= record::LIMIT,
            "Invalid local root map"
        );
        let roots: Roots = serde_json::from_reader(fs::File::open(local)?.take(record::LIMIT + 1))?;
        for base in roots.values() {
            separate(dir, base)?;
        }
        Ok(Some(roots))
    }

    fn decode(bytes: &[u8], roots: Option<Roots>) -> Result<Self> {
        let mut map: Self = serde_json::from_slice(bytes)?;
        for (name, entry) in &map.files {
            validate_relative(&entry.relative)?;
            ensure!(
                *name == format!("Root-{}/{}", entry.root, entry.relative)
                    && entry.id == hash(&serde_json::to_vec(&(name, &entry.sha256))?),
                "Invalid referenced identity"
            );
        }
        if let Some(roots) = roots {
            ensure!(
                map.files
                    .values()
                    .all(|entry| roots.contains_key(&entry.root)),
                "Incomplete local root map"
            );
            map.roots = roots;
        }
        Ok(map)
    }

    pub(super) fn open(dir: &Path) -> Result<(Value, Option<Self>)> {
        let meta = checkpoint(dir)?;
        let Some((fingerprint, bytes)) = Self::read_index(dir, &meta)? else {
            return Ok((meta, None));
        };
        let map = Self::decode(&bytes, Self::approved_roots(dir, &fingerprint)?)?;
        Ok((meta, Some(map)))
    }

    pub(super) fn load(dir: &Path) -> Result<Option<Self>> {
        Ok(Self::open(dir)?.1)
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &String> {
        self.files.keys()
    }

    fn source(&self, name: &str, expected: &Value) -> Result<(&Source, &Path)> {
        let entry = self.files.get(name).context("Unknown referenced photo")?;
        ensure!(
            *expected == entry.sha256,
            "Original does not match the reference index"
        );
        let base = self
            .roots
            .get(&entry.root)
            .context("Approve the source folder on this computer")?;
        Ok((entry, base))
    }

    pub(super) fn inspect(&self, name: &str, expected: &Value) -> Result<Option<(u64, i64)>> {
        ensure!(
            self.files
                .get(name)
                .is_some_and(|entry| *expected == entry.sha256),
            "Edit file belongs to another referenced photo"
        );
        let Ok((entry, base)) = self.source(name, expected) else {
            return Ok(None);
        };
        Ok(resolve(base, &entry.relative).and_then(|p| stamp(&p)).ok())
    }

    // A disconnected drive cannot veto a local edit to an existing version.
    // A redirected file or a connected replacement must still fail validation.
    pub(super) fn for_edit(&self, row: &Value) -> Result<Option<PathBuf>> {
        let (entry, base) = self.source(text(&row["path"]), &row["source"])?;
        let candidate = within(base, &base.join(&entry.relative))?;
        ensure!(!base.is_symlink(), "Referenced drive was redirected");
        if !candidate.try_exists()? {
            return Ok(None);
        }
        Ok(Some(resolve(base, &entry.relative)?))
    }

    // Only callers that verify the source hash themselves may use this path.
    pub(super) fn checked_path(&self, row: &Value) -> Result<PathBuf> {
        let (entry, base) = self.source(text(&row["path"]), &row["source"])?;
        let path = resolve(base, &entry.relative)?;
        ensure!(photo::photo(&path), "Expected a referenced photograph");
        Ok(path)
    }

    pub(super) fn original(&self, row: &Value) -> Result<PathBuf> {
        let name = text(&row["path"]);
        self.source(name, &row["source"])?;
        self.by_name(name)
    }

    pub(super) fn by_name(&self, name: &str) -> Result<PathBuf> {
        let entry = self
            .files
            .get(name)
            .context("Unknown referenced original")?;
        let base = self
            .roots
            .get(&entry.root)
            .context("Check the source drive")?;
        let path = resolve(base, &entry.relative)?;
        ensure!(
            photo::photo(&path) && digest(&path)? == entry.sha256,
            "Referenced original changed. Check the source drive."
        );
        Ok(path)
    }
}

// Keep just the current photo across slider updates. Recheck the complete
// index digest and local approval even when the decoded pixels are resident.
#[derive(Default)]
pub(super) struct Preview {
    fingerprint: String,
    current: Map,
}

impl Preview {
    pub(super) fn path(&mut self, dir: &Path, row: &Value) -> Result<Option<PathBuf>> {
        let Some((fingerprint, bytes)) = Map::read_index(dir, &checkpoint(dir)?)? else {
            ensure!(
                self.fingerprint.is_empty(),
                "Missing referenced project index"
            );
            return Ok(None);
        };
        let roots = Map::approved_roots(dir, &fingerprint)?
            .context("Approve the source folder on this computer")?;
        let name = text(&row["path"]);
        if self.fingerprint != fingerprint
            || self.current.roots != roots
            || !self.current.files.contains_key(name)
        {
            let mut map = Map::decode(&bytes, Some(roots))?;
            let entry = map.files.remove(name).context("Unknown referenced photo")?;
            self.current.files.clear();
            self.current.files.insert(name.to_owned(), entry);
            self.current.roots = map.roots;
            self.fingerprint = fingerprint;
        }
        self.current.checked_path(row).map(Some)
    }
}

pub(super) fn check_output(dir: &Path, output: &Path) -> Result<()> {
    if let Some(map) = Map::load(dir)? {
        let target = destination(output)?;
        ensure!(
            !map.roots.is_empty()
                && !target.starts_with(dir)
                && !map.roots.values().any(|root| target.starts_with(root)),
            "Choose an output outside the project and all referenced folders"
        );
    }
    Ok(())
}

pub(super) fn require_copy(dir: &Path) -> Result<()> {
    ensure!(
        checkpoint(dir)?["format"] != FORMAT,
        "This operation requires a project with copied originals"
    );
    Ok(())
}
