-- Self-building canonical manga catalog & Steam-style social layer (zero chapter hosting)
CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE IF NOT EXISTS canonical_works (
    work_id TEXT PRIMARY KEY,
    canonical_title TEXT NOT NULL,
    normalized_title TEXT NOT NULL,
    normalized_author TEXT,
    mal_id BIGINT UNIQUE,
    anilist_id BIGINT UNIQUE,
    mangaupdates_id TEXT UNIQUE,
    mangadex_id TEXT UNIQUE,
    kitsu_id BIGINT UNIQUE,
    canonical_tags TEXT[] NOT NULL DEFAULT '{}',
    created_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_canonical_works_norm_title_trgm
    ON canonical_works USING GIN (normalized_title gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_canonical_works_norm_title_btree
    ON canonical_works (normalized_title);

CREATE TABLE IF NOT EXISTS work_aliases (
    id BIGSERIAL PRIMARY KEY,
    work_id TEXT NOT NULL REFERENCES canonical_works(work_id) ON DELETE CASCADE,
    normalized_alias TEXT NOT NULL,
    raw_title TEXT NOT NULL,
    UNIQUE (work_id, normalized_alias)
);

CREATE INDEX IF NOT EXISTS idx_work_aliases_trgm
    ON work_aliases USING GIN (normalized_alias gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_work_aliases_norm_alias_btree
    ON work_aliases (normalized_alias);

CREATE TABLE IF NOT EXISTS work_ratings (
    work_id TEXT NOT NULL REFERENCES canonical_works(work_id) ON DELETE CASCADE,
    user_sub TEXT NOT NULL,
    author_handle TEXT NOT NULL DEFAULT '',
    stars SMALLINT NOT NULL CHECK (stars >= 1 AND stars <= 5),
    review TEXT,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (work_id, user_sub)
);

ALTER TABLE work_ratings ADD COLUMN IF NOT EXISTS author_handle TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS work_comments (
    id TEXT PRIMARY KEY,
    work_id TEXT NOT NULL REFERENCES canonical_works(work_id) ON DELETE CASCADE,
    chapter_number DOUBLE PRECISION,
    user_sub TEXT NOT NULL,
    author_handle TEXT NOT NULL,
    body TEXT NOT NULL,
    is_spoiler BOOLEAN NOT NULL DEFAULT FALSE,
    created_at_ms BIGINT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_work_comments_work_chapter
    ON work_comments (work_id, chapter_number, created_at_ms DESC);
