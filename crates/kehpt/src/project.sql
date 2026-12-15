CREATE TABLE IF NOT EXISTS images (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    path        TEXT UNIQUE NOT NULL,
    filename    TEXT NOT NULL,
    ext         TEXT NOT NULL,
    size_bytes  INTEGER,
    capture_ts  REAL,
    camera      TEXT,
    lens        TEXT,
    iso         INTEGER,
    shutter     REAL,
    aperture    REAL,
    focal_mm    REAL,
    preview_path TEXT,
    ingested_at REAL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
);

CREATE TABLE IF NOT EXISTS scores (
    image_id        INTEGER PRIMARY KEY REFERENCES images(id),
    sharpness       REAL,
    lap_variance    REAL,
    exposure        REAL,
    mean_luminance  REAL,
    highlight_clip  REAL,
    shadow_clip     REAL,
    face_count      INTEGER DEFAULT 0,
    blink_flag      INTEGER DEFAULT 0,
    min_ear         REAL,
    expression      REAL,
    composite       REAL,
    taste_score     REAL,
    scored_at       REAL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
);

CREATE TABLE IF NOT EXISTS groups (
    group_id        INTEGER,
    image_id        INTEGER REFERENCES images(id),
    is_candidate    INTEGER DEFAULT 0,
    phash           TEXT,
    PRIMARY KEY (group_id, image_id)
);

CREATE TABLE IF NOT EXISTS selections (
    image_id        INTEGER PRIMARY KEY REFERENCES images(id),
    selected        INTEGER NOT NULL,
    star            INTEGER DEFAULT 0,
    colour_label    TEXT DEFAULT '',
    pick_flag       TEXT DEFAULT '',
    reason          TEXT DEFAULT '',
    ai_confidence   REAL,
    human_override  INTEGER DEFAULT 0,
    selected_at     REAL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
);

CREATE TABLE IF NOT EXISTS corrections (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    image_id        INTEGER REFERENCES images(id),
    ai_decision     INTEGER,
    human_decision  INTEGER,
    composite_score REAL,
    embedding_json  TEXT,
    corrected_at    REAL DEFAULT (CAST(strftime('%s','now') AS INTEGER))
);

CREATE TABLE IF NOT EXISTS project_meta (
    key     TEXT PRIMARY KEY,
    value   TEXT
);

CREATE INDEX IF NOT EXISTS idx_images_ts ON images(capture_ts);
CREATE INDEX IF NOT EXISTS idx_groups_gid ON groups(group_id);
CREATE INDEX IF NOT EXISTS idx_selections_sel ON selections(selected);

-- The RAW owns the single review decision. Both originals keep their own
-- identity, digest and preview for recovery and switching back to file mode.
CREATE TABLE IF NOT EXISTS raw_jpeg_pairs (
    raw_id INTEGER PRIMARY KEY REFERENCES images(id),
    jpeg_id INTEGER NOT NULL UNIQUE REFERENCES images(id),
    CHECK(raw_id <> jpeg_id)
);
