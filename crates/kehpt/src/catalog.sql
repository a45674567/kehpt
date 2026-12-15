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
