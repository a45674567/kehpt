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

// A portable identity binds the complete virtual path (including the root)
// to the expected original. Keep the serialized tuple stable across versions.
fn identity(name: &str, sha: &str) -> Result<sha2::digest::Output<Sha256>> {
    Ok(Sha256::digest(serde_json::to_vec(&(name, sha))?))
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

struct Index<'a> {
    key: &'a str,
    file: fs::File,
}

impl<'a> Index<'a> {
    fn open(dir: &Path, meta: &'a Value) -> Result<Option<Self>> {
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
        Ok(Some(Self {
            key,
            file: fs::File::open(path)?,
        }))
    }

    fn verified_bytes(self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= LIMIT && hash(&bytes) == self.key,
            "Reference index changed"
        );
        Ok(bytes)
    }

    // The expected bytes have already passed the checkpoint hash check.
    // Compare everything, including EOF, even when size and timestamp match.
    fn verify_again(mut self, expected: &[u8]) -> Result<()> {
        if expected.is_empty() {
            ensure!(
                digest_reader(self.file.take(LIMIT + 1))? == self.key,
                "Reference index changed"
            );
            return Ok(());
        }
        let mut buf = vec![0; expected.len().min(64 * 1024)];
        for chunk in expected.chunks(buf.len()) {
            let part = &mut buf[..chunk.len()];
            self.file
                .read_exact(part)
                .context("Reference index changed")?;
            ensure!(part == chunk, "Reference index changed");
        }
        ensure!(
            self.file.read(&mut buf[..1])? == 0,
            "Reference index changed"
        );
        Ok(())
    }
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
            id: format!("{:x}", identity(&name, sha)?),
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

    fn decode(
        bytes: &[u8],
        roots: Option<Roots>,
        mut record: impl FnMut([u8; 32], i64),
    ) -> Result<Self> {
        let mut map: Self = serde_json::from_slice(bytes)?;
        for (name, entry) in &map.files {
            validate_relative(&entry.relative)?;
            let id = identity(name, &entry.sha256)?;
            ensure!(
                *name == format!("Root-{}/{}", entry.root, entry.relative)
                    && entry.id == format!("{id:x}"),
                "Invalid referenced identity"
            );
            record(id.into(), entry.root);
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

    fn read(dir: &Path) -> Result<(Value, Option<Self>, Vec<u8>)> {
        let meta = checkpoint(dir)?;
        let Some(index) = Index::open(dir, &meta)? else {
            return Ok((meta, None, Vec::new()));
        };
        let key = index.key;
        let bytes = index.verified_bytes()?;
        let map = Self::decode(&bytes, Self::approved_roots(dir, key)?, |_, _| {})?;
        Ok((meta, Some(map), bytes))
    }

    pub(super) fn open(dir: &Path) -> Result<(Value, Option<Self>)> {
        let (meta, map, _) = Self::read(dir)?;
        Ok((meta, map))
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

// Larger indexes use the streaming hash check on subsequent reads.
fn retained_bytes(bytes: Vec<u8>) -> Box<[u8]> {
    if bytes.len() <= 4 << 20 {
        bytes.into_boxed_slice()
    } else {
        Box::default()
    }
}

// Keep 40 bytes per original instead of retaining every path and digest string.
#[derive(Default)]
pub(super) struct Preview {
    fingerprint: String,
    verified: Box<[u8]>,
    roots: Roots,
    entries: Box<[([u8; 32], i64)]>,
}

impl Preview {
    pub(super) fn path(&mut self, dir: &Path, row: &Value) -> Result<Option<PathBuf>> {
        let meta = checkpoint(dir)?;
        let Some(index) = Index::open(dir, &meta)? else {
            ensure!(
                self.fingerprint.is_empty(),
                "Missing referenced project index"
            );
            return Ok(None);
        };
        let key = index.key;
        let roots =
            Map::approved_roots(dir, key)?.context("Approve the source folder on this computer")?;
        if self.fingerprint == key && self.roots == roots {
            index.verify_again(&self.verified)?;
        } else {
            let bytes = index.verified_bytes()?;
            let mut entries = Vec::new();
            let map = Map::decode(&bytes, Some(roots), |id, root| entries.push((id, root)))?;
            entries.sort_unstable();
            *self = Self {
                fingerprint: key.to_owned(),
                verified: retained_bytes(bytes),
                roots: map.roots,
                entries: entries.into_boxed_slice(),
            };
        }

        // Decode validated the exact Root-N prefix and relative path for
        // every identity. Only the matching record may select a local root.
        let name = text(&row["path"]);
        let sha = row["source"]
            .as_str()
            .context("Missing referenced identity")?;
        let id: [u8; 32] = identity(name, sha)?.into();
        let pos = self
            .entries
            .binary_search_by_key(&id, |entry| entry.0)
            .map_err(|_| anyhow::anyhow!("Original does not match the reference index"))?;
        let root = self.entries[pos].1;
        let base = self.roots.get(&root).context("Check the source drive")?;
        let relative = name
            .strip_prefix(&format!("Root-{root}/"))
            .context("Invalid referenced path")?;
        let path = resolve(base, relative)?;
        ensure!(photo::photo(&path), "Expected a referenced photograph");
        Ok(Some(path))
    }
}

fn validate_output(dir: &Path, output: &Path, links: Option<&Map>) -> Result<()> {
    if let Some(map) = links {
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

pub(super) fn check_output(dir: &Path, output: &Path) -> Result<()> {
    validate_output(dir, output, Map::load(dir)?.as_ref())
}

// A batch must finish against the same index and approved drives it started
// with. A reviewed remap can be picked up by a new delivery, never mid-batch.
pub(super) struct Batch {
    pub(super) map: Option<Map>,
    fingerprint: String,
    verified: Box<[u8]>,
}

impl Batch {
    pub(super) fn start(dir: &Path, output: &Path) -> Result<(Value, Self)> {
        let (meta, map, bytes) = Map::read(dir)?;
        validate_output(dir, output, map.as_ref())?;
        let fingerprint = text(&meta["references"]).to_owned();
        Ok((
            meta,
            Self {
                map,
                fingerprint,
                verified: retained_bytes(bytes),
            },
        ))
    }

    pub(super) fn recheck(&self, dir: &Path) -> Result<()> {
        let meta = checkpoint(dir)?;
        match (&self.map, Index::open(dir, &meta)?) {
            (None, None) => Ok(()),
            (Some(map), Some(index)) if self.fingerprint == index.key => {
                ensure!(
                    Map::approved_roots(dir, index.key)?.as_ref() == Some(&map.roots),
                    "Approved source folders changed. Check the delivery again."
                );
                index.verify_again(&self.verified)
            }
            _ => anyhow::bail!("Project storage changed. Check the delivery again."),
        }
    }

    pub(super) fn before_write(&self, dir: &Path, output: &Path) -> Result<()> {
        self.recheck(dir)?;
        ensure!(
            destination(output)? == output && !output.try_exists()?,
            "Output location changed. Check the delivery again."
        );
        Ok(())
    }

    // The caller must still verify the source digest before using the path.
    pub(super) fn path_for_verification(&self, dir: &Path, row: &Value) -> Result<PathBuf> {
        self.recheck(dir)?;
        match &self.map {
            Some(map) => map.checked_path(row),
            None => local_original(dir, row),
        }
    }
}

pub(super) fn require_copy(dir: &Path) -> Result<()> {
    ensure!(
        checkpoint(dir)?["format"] != FORMAT,
        "This operation requires a project with copied originals"
    );
    Ok(())
}
