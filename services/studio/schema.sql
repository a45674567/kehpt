PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS pull_rates(id INTEGER PRIMARY KEY CHECK(id=1), card TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pull_usage(period TEXT,category TEXT,calls INTEGER NOT NULL,
    requested INTEGER NOT NULL,charged INTEGER NOT NULL,PRIMARY KEY(period,category));
CREATE TABLE IF NOT EXISTS revisions(rev TEXT PRIMARY KEY,project TEXT,seal TEXT,created INTEGER);
CREATE TABLE IF NOT EXISTS heads(project TEXT PRIMARY KEY, rev TEXT);
CREATE TABLE IF NOT EXISTS assets(rev TEXT,fid TEXT,asset TEXT,name TEXT,path TEXT,digest TEXT,
    info TEXT DEFAULT '{}', PRIMARY KEY(rev,fid));
CREATE TABLE IF NOT EXISTS spans(rev TEXT,fid TEXT,start_ms INTEGER,end_ms INTEGER,kind TEXT,body TEXT);
CREATE INDEX IF NOT EXISTS timeline ON spans(rev,fid,start_ms);
CREATE TABLE IF NOT EXISTS tag_reviews(
 id TEXT PRIMARY KEY, rev TEXT NOT NULL, fid TEXT NOT NULL, digest TEXT NOT NULL,
 start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL, label TEXT NOT NULL, origin TEXT NOT NULL,
 evidence TEXT NOT NULL UNIQUE, state TEXT NOT NULL CHECK(state IN ('pending','approved','rejected')));
CREATE INDEX IF NOT EXISTS tag_lookup ON tag_reviews(rev,fid,state,start_ms);
-- Separate from sign-in accounts and excluded from workspace backups.
CREATE TABLE IF NOT EXISTS video_consent(
 id TEXT PRIMARY KEY, rev TEXT NOT NULL, fid TEXT NOT NULL, digest TEXT NOT NULL,
 frame_map TEXT NOT NULL, alias TEXT NOT NULL, issued INTEGER NOT NULL, expires INTEGER NOT NULL,
 UNIQUE(rev,fid,alias));
CREATE INDEX IF NOT EXISTS consent_alias ON video_consent(alias,rev);
CREATE TABLE IF NOT EXISTS appearances(
 id TEXT PRIMARY KEY, consent TEXT NOT NULL REFERENCES video_consent(id) ON DELETE CASCADE,
 start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL CHECK(end_ms>start_ms AND start_ms>=0),
 UNIQUE(consent,start_ms,end_ms));
CREATE TABLE IF NOT EXISTS views(name TEXT PRIMARY KEY,query TEXT,fields TEXT);
CREATE TABLE IF NOT EXISTS review_drives(project TEXT PRIMARY KEY,drive TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS review_policy(
    id TEXT PRIMARY KEY,drive TEXT,project TEXT,folder TEXT,fid TEXT,subject TEXT,guests INTEGER NOT NULL,
    permission TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS grants(id TEXT PRIMARY KEY,token TEXT UNIQUE,rev TEXT,scope TEXT,
    role TEXT,expires INTEGER,enabled INTEGER,passhash TEXT,brand TEXT,subject TEXT);
CREATE TABLE IF NOT EXISTS notes(id TEXT PRIMARY KEY,rev TEXT,fid TEXT,digest TEXT,author TEXT,
    kind TEXT,body TEXT,start_ms INTEGER,end_ms INTEGER,region TEXT,parent TEXT,internal INTEGER,
    created INTEGER, UNIQUE(author,id));
CREATE TABLE IF NOT EXISTS audit(id INTEGER PRIMARY KEY,stamp INTEGER,actor TEXT,action TEXT,detail TEXT);
CREATE TABLE IF NOT EXISTS sessions(token TEXT PRIMARY KEY,grant_id TEXT,expires INTEGER);
CREATE TABLE IF NOT EXISTS people(subject TEXT PRIMARY KEY,active INTEGER);
CREATE TABLE IF NOT EXISTS edits(
    id TEXT PRIMARY KEY, project TEXT NOT NULL, base TEXT NOT NULL, path TEXT NOT NULL,
    editor TEXT NOT NULL, expires INTEGER NOT NULL, state TEXT NOT NULL, fence TEXT,
    revision TEXT UNIQUE, seal TEXT, digest TEXT, previous TEXT);
CREATE INDEX IF NOT EXISTS edit_lookup ON edits(project,path,state);
-- Issued capabilities and client queues are local to one machine. Do not back them up.
CREATE TABLE IF NOT EXISTS sync_tickets(
    id TEXT PRIMARY KEY REFERENCES edits(id), token_hash TEXT NOT NULL UNIQUE,
    fid TEXT NOT NULL, disabled INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS sync_queue(
    id TEXT PRIMARY KEY, base TEXT NOT NULL, path TEXT NOT NULL, digest TEXT NOT NULL,
    content BLOB NOT NULL, receipt TEXT);
-- Blocks belong to the local queue or one remote upload, never a published revision.
CREATE TABLE IF NOT EXISTS sync_media(
    id TEXT PRIMARY KEY REFERENCES sync_tickets(id),spec TEXT NOT NULL,plan TEXT);
CREATE TABLE IF NOT EXISTS sync_drafts(
    id TEXT PRIMARY KEY REFERENCES sync_queue(id),plan TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sync_blocks(
    owner TEXT NOT NULL,digest TEXT NOT NULL,content BLOB NOT NULL,PRIMARY KEY(owner,digest));
CREATE TRIGGER IF NOT EXISTS sync_disable AFTER INSERT ON people WHEN NEW.active=0
BEGIN
    UPDATE sync_tickets SET disabled=1 WHERE id IN (SELECT id FROM edits WHERE editor=NEW.subject);
END;
-- Both the operator CLI and SCIM replace rows on deactivation. Re-enabling
-- an account must never restore its previous right to advance a project.
CREATE TRIGGER IF NOT EXISTS edit_disable AFTER INSERT ON people WHEN NEW.active=0
BEGIN
    UPDATE edits SET state='revoked',fence='account disabled'
        WHERE editor=NEW.subject AND state IN ('open','ready');
END;
-- Remember an intervening head change even if someone later restores the base.
CREATE TRIGGER IF NOT EXISTS edit_publish AFTER INSERT ON heads
BEGIN
    UPDATE edits SET fence='head changed' WHERE project=NEW.project
        AND state IN ('open','ready') AND base<>NEW.rev AND fence IS NULL;
END;
CREATE TRIGGER IF NOT EXISTS edit_choose AFTER UPDATE OF rev ON heads WHEN OLD.rev<>NEW.rev
BEGIN
    UPDATE edits SET fence='head changed' WHERE project=NEW.project
        AND state IN ('open','ready') AND fence IS NULL;
END;
CREATE TABLE IF NOT EXISTS outbox(id TEXT PRIMARY KEY,body TEXT,sent INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS attachments(
 note TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
 name TEXT NOT NULL, digest TEXT NOT NULL, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS review_handles(
 grant_id TEXT PRIMARY KEY REFERENCES grants(id) ON DELETE CASCADE,
 rev TEXT NOT NULL, handle TEXT NOT NULL, UNIQUE(rev,handle));
CREATE TABLE IF NOT EXISTS mentions(
 note TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
 recipient TEXT NOT NULL REFERENCES review_handles(grant_id) ON DELETE CASCADE);
CREATE INDEX IF NOT EXISTS mention_recipient ON mentions(recipient);
