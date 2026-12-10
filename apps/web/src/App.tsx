import { useEffect, useState } from "react";

interface WorkSummary {
  workId: string;
  canonicalTitle: string;
  averageRating: number;
  ratingCount: number;
  commentCount: number;
  userRating?: number | null;
}

interface CommentRecord {
  id: string;
  workId: string;
  chapterNumber?: number | null;
  authorHandle: string;
  body: string;
  isSpoiler: boolean;
  createdAtMs: number;
}

const API_BASE = (import.meta.env.VITE_API_BASE_URL as string | undefined)?.replace(/\/$/, "") || "http://localhost:8080";

export function App() {
  const [query, setQuery] = useState("");
  const [works, setWorks] = useState<WorkSummary[]>([]);
  const [selected, setSelected] = useState<WorkSummary | null>(null);
  const [comments, setComments] = useState<CommentRecord[]>([]);
  const [revealed, setRevealed] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const ctrl = new AbortController();
    const url = query.trim()
      ? `${API_BASE}/v1/works?q=${encodeURIComponent(query.trim())}`
      : `${API_BASE}/v1/works`;
    fetch(url, { signal: ctrl.signal })
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((data: { works: WorkSummary[] }) => {
        setWorks(data.works);
        setError(null);
      })
      .catch((err: unknown) => {
        if ((err as { name?: string })?.name !== "AbortError") {
          setError("API offline — start services/api to browse live canonical catalog.");
        }
      });
    return () => ctrl.abort();
  }, [query]);

  useEffect(() => {
    if (!selected) {
      setComments([]);
      return;
    }
    fetch(`${API_BASE}/v1/works/${selected.workId}/comments`)
      .then((r) => (r.ok ? r.json() : { comments: [] }))
      .then((data: { comments: CommentRecord[] }) => setComments(data.comments))
      .catch(() => setComments([]));
  }, [selected]);

  return (
    <div className="shell">
      <header className="header">
        <div>
          <h1>MSync Cloud</h1>
          <p className="subtitle">
            Self-building canonical catalog, star ratings &amp; chapter discussions — zero chapter hosting.
          </p>
        </div>
        <input
          className="search"
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search canonical titles…"
        />
      </header>

      {error && <div className="notice">{error}</div>}

      <main className="grid">
        <section className="panel">
          <h2>Canonical Works ({works.length})</h2>
          {works.length === 0 ? (
            <p className="muted">
              Works appear automatically as Mihon Sync readers opt into msync-cloud.
            </p>
          ) : (
            <ul className="work-list">
              {works.map((w) => (
                <li
                  key={w.workId}
                  className={selected?.workId === w.workId ? "work-item active" : "work-item"}
                  onClick={() => setSelected(w)}
                >
                  <strong>{w.canonicalTitle}</strong>
                  <span className="meta">
                    ★ {w.averageRating.toFixed(1)} ({w.ratingCount}) · {w.commentCount} comments
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel">
          <h2>{selected ? selected.canonicalTitle : "Select a title"}</h2>
          {selected ? (
            <>
              <p className="meta">
                Work ID: <code>{selected.workId}</code> · Average ★ {selected.averageRating.toFixed(1)} ({selected.ratingCount} ratings)
              </p>
              <h3>Community Discussions</h3>
              {comments.length === 0 ? (
                <p className="muted">No comments yet.</p>
              ) : (
                <ul className="comment-list">
                  {comments.map((c) => {
                    const isHidden = c.isSpoiler && !revealed[c.id];
                    return (
                      <li key={c.id} className="comment-card">
                        <div className="comment-head">
                          <strong>{c.authorHandle}</strong>
                          {c.chapterNumber != null && <span className="pill">Ch. {c.chapterNumber}</span>}
                        </div>
                        {isHidden ? (
                          <button
                            className="spoiler-btn"
                            onClick={() => setRevealed((prev) => ({ ...prev, [c.id]: true }))}
                          >
                            Spoiler — click to reveal
                          </button>
                        ) : (
                          <p>{c.body}</p>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
            </>
          ) : (
            <p className="muted">Pick any canonical work on the left to view community ratings and spoiler-tagged chapter comments.</p>
          )}
        </section>
      </main>
    </div>
  );
}
