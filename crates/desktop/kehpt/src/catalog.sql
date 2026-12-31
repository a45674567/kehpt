CREATE TABLE IF NOT EXISTS drives (
 id INTEGER PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, root TEXT UNIQUE,
 depth TEXT, scanned REAL);
CREATE TABLE IF NOT EXISTS assets (
 id INTEGER PRIMARY KEY, drive INTEGER REFERENCES drives(id), path TEXT,
 size INTEGER, mtime INTEGER, depth TEXT, preview TEXT, phash TEXT,
 rgb TEXT, digest TEXT, camera TEXT, captured REAL, present INTEGER,
 UNIQUE(drive,path));
CREATE INDEX IF NOT EXISTS by_drive ON assets(drive,present);
CREATE INDEX IF NOT EXISTS by_digest ON assets(digest) WHERE present=1 AND depth='deep';
CREATE TABLE IF NOT EXISTS speech (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 version TEXT NOT NULL, requested TEXT, language TEXT, body TEXT NOT NULL, segments TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS media (
 asset INTEGER PRIMARY KEY REFERENCES assets(id), info TEXT, transcript TEXT);
CREATE TABLE IF NOT EXISTS labels (
 asset INTEGER REFERENCES assets(id), kind TEXT, name TEXT COLLATE NOCASE,
 PRIMARY KEY(asset,kind,name));
CREATE INDEX IF NOT EXISTS by_label ON labels(kind,name,asset);
CREATE TABLE IF NOT EXISTS searches (name TEXT PRIMARY KEY COLLATE NOCASE, query TEXT);
CREATE TABLE IF NOT EXISTS filtered_searches (
 name TEXT PRIMARY KEY COLLATE NOCASE, query TEXT NOT NULL, mode TEXT,
 drive TEXT, folder TEXT, album TEXT, duplicates TEXT);
CREATE TABLE IF NOT EXISTS search_modes (
 name TEXT PRIMARY KEY COLLATE NOCASE REFERENCES searches(name) ON DELETE CASCADE,
 mode TEXT NOT NULL CHECK (mode='semantic'));
CREATE TABLE IF NOT EXISTS photo_vectors (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 preview TEXT NOT NULL, version TEXT NOT NULL,
 vector BLOB NOT NULL CHECK (length(vector)=2048));
CREATE TABLE IF NOT EXISTS asset_details (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 preview TEXT, details TEXT NOT NULL, opted_in INTEGER NOT NULL,
 place TEXT, latitude REAL, longitude REAL);
CREATE INDEX IF NOT EXISTS by_place ON asset_details(place) WHERE place IS NOT NULL;
CREATE TABLE IF NOT EXISTS face_scans (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 preview TEXT NOT NULL, pixels_w INTEGER NOT NULL, pixels_h INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS face_regions (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 asset INTEGER NOT NULL REFERENCES face_scans(asset) ON DELETE CASCADE,
 x INTEGER NOT NULL, y INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL,
 signature INTEGER NOT NULL, person TEXT COLLATE NOCASE, revision INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS by_face_asset ON face_regions(asset);
CREATE INDEX IF NOT EXISTS by_person ON face_regions(person,asset);
CREATE TRIGGER IF NOT EXISTS invalidate_faces AFTER UPDATE OF preview,digest,size,mtime ON assets
 WHEN NEW.preview IS NOT OLD.preview OR NEW.digest IS NOT OLD.digest
   OR NEW.size IS NOT OLD.size OR NEW.mtime IS NOT OLD.mtime
 BEGIN DELETE FROM face_scans WHERE asset=OLD.id; END;

-- Earlier clients expect exactly 512 little-endian floats in photo_vectors.
-- Keep the shorter representation separate so they never misread the bytes.
CREATE TABLE IF NOT EXISTS compact_vectors (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 preview TEXT NOT NULL, version TEXT NOT NULL,
 vector BLOB NOT NULL CHECK (length(vector)=1024));
CREATE VIEW IF NOT EXISTS photo_index AS
 SELECT asset,preview,version,vector FROM compact_vectors
 UNION ALL
 SELECT asset,preview,version,vector FROM photo_vectors v
 WHERE NOT EXISTS (SELECT 1 FROM compact_vectors c
                   WHERE c.asset=v.asset AND c.preview=v.preview AND c.version=v.version);
CREATE TRIGGER IF NOT EXISTS invalidate_compact AFTER UPDATE OF preview ON assets
 WHEN NEW.preview IS NOT OLD.preview
 BEGIN DELETE FROM compact_vectors WHERE asset=OLD.id; END;
CREATE TABLE IF NOT EXISTS visual_fingerprints (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 preview TEXT NOT NULL, pixels TEXT, hashes BLOB, colors BLOB);
CREATE TABLE IF NOT EXISTS rejected_faces (
 face INTEGER PRIMARY KEY REFERENCES face_regions(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS face_exclusions (
 anchor INTEGER NOT NULL REFERENCES face_regions(id) ON DELETE CASCADE,
 candidate INTEGER NOT NULL REFERENCES face_regions(id) ON DELETE CASCADE,
 PRIMARY KEY(anchor,candidate), CHECK(anchor<candidate));
CREATE INDEX IF NOT EXISTS by_candidate ON face_exclusions(candidate,anchor);
CREATE TRIGGER IF NOT EXISTS invalidate_visual AFTER UPDATE OF preview,present ON assets
 WHEN NEW.present=1
 BEGIN DELETE FROM visual_fingerprints WHERE asset=OLD.id AND (preview IS NOT NEW.preview OR pixels IS NULL); END;

CREATE TABLE IF NOT EXISTS dismissed_copies (
 left_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
 right_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
 left_preview TEXT NOT NULL, right_preview TEXT NOT NULL,
 PRIMARY KEY(left_id,right_id), CHECK(left_id<right_id));
CREATE INDEX IF NOT EXISTS by_right_copy ON dismissed_copies(right_id,left_id);
CREATE TRIGGER IF NOT EXISTS expire_dismissals AFTER UPDATE OF preview,digest,size,mtime ON assets
 WHEN NEW.preview IS NOT OLD.preview OR NEW.digest IS NOT OLD.digest
   OR NEW.size IS NOT OLD.size OR NEW.mtime IS NOT OLD.mtime
 BEGIN DELETE FROM dismissed_copies WHERE left_id=OLD.id OR right_id=OLD.id; END;

-- Never expose a search without its reference or negative prompt to older clients.
-- Keep the search if an asset disappears, so its owner can review or remove it.
CREATE TABLE IF NOT EXISTS visual_searches (
 name TEXT PRIMARY KEY COLLATE NOCASE, query TEXT NOT NULL,
 mode TEXT CHECK(mode='semantic'), drive TEXT, folder TEXT, album TEXT, duplicates TEXT,
 similar INTEGER, reference_key TEXT, negative TEXT,
 CHECK((similar IS NULL)=(reference_key IS NULL)),
 CHECK(similar IS NOT NULL OR negative IS NOT NULL),
 CHECK(negative IS NULL OR mode IS 'semantic'));

-- Keep the bytes chosen for an album independent of later path rescans.
-- Historical memberships have no trustworthy baseline. Never backfill them.
CREATE TABLE IF NOT EXISTS album_pins (
 asset INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
 album TEXT NOT NULL COLLATE NOCASE,
 digest TEXT NOT NULL CHECK(length(digest)=64),
 basis TEXT NOT NULL,
 PRIMARY KEY(asset,album));
CREATE TRIGGER IF NOT EXISTS pin_album_insert AFTER INSERT ON labels
 WHEN NEW.kind='album' BEGIN
 INSERT OR IGNORE INTO album_pins(asset,album,digest,basis)
 SELECT NEW.asset,NEW.name,digest,'catalogue' FROM assets
 WHERE id=NEW.asset AND length(digest)=64;
END;
CREATE TRIGGER IF NOT EXISTS pin_album_delete AFTER DELETE ON labels
 WHEN OLD.kind='album' BEGIN
 DELETE FROM album_pins WHERE asset=OLD.asset AND album=OLD.name;
END;

-- Private mappings for direct album exports. Never embed these keys in the list.
CREATE TABLE IF NOT EXISTS oml_albums (
 album TEXT PRIMARY KEY COLLATE NOCASE,
 project TEXT NOT NULL UNIQUE,
 head TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS oml_members (
 project TEXT NOT NULL REFERENCES oml_albums(project) ON DELETE CASCADE,
 asset INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
 public_asset TEXT NOT NULL UNIQUE,
 public_file TEXT NOT NULL UNIQUE,
 digest TEXT NOT NULL,
 PRIMARY KEY(project,asset));
