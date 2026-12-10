import { useEffect, useMemo, useState } from "react";
import {
  clearSession,
  completeOidcCallbackIfPresent,
  getStoredToken,
  isOidcConfigured,
  setStoredToken,
  startOidcLogin,
} from "./oidc";

interface WorkSummary {
  workId: string;
  canonicalTitle: string;
  averageRating: number;
  ratingCount: number;
  commentCount: number;
  userRating?: number | null;
}

interface ReviewRecord {
  workId: string;
  authorHandle: string;
  stars: number;
  review: string;
  updatedAtMs: number;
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

interface CatalogStats {
  workCount: number;
  ratingCount: number;
  commentCount: number;
  storageBackend: string;
}

interface SyncLibraryEntry {
  title: string;
  author?: string;
  chaptersRead: number;
  totalChapters: number;
  isNsfw?: boolean;
  category?: string;
}

const API_BASE =
  (import.meta.env.VITE_API_BASE_URL as string | undefined)?.replace(/\/$/, "") ||
  "http://localhost:8080";

const I18N = {
  id: {
    subtitle: "Katalog kanonik otomatis, rating bintang, & diskusi per chapter — tanpa hosting chapter.",
    tabCommunity: "Komunitas & Diskusi",
    tabLibrary: "Pustaka & Statistik Sync",
    signIn: "Masuk Akun GLC",
    signOut: "Keluar",
    signedIn: "Sesi aktif",
    devTokenPlaceholder: "Dev bearer token (lokal)…",
    applyToken: "Pakai Token",
    searchPlaceholder: "Cari judul manga kanonik…",
    addTitle: "+ Resolve Judul",
    worksHeading: "Judul Komunitas",
    sortRating: "Rating Tertinggi",
    sortDiscussed: "Paling Ramai",
    emptyWorks: "Belum ada judul. Judul otomatis muncul saat pembaca Mihon Sync mengaktifkan msync-cloud atau klik '+ Resolve Judul'.",
    rateHeading: "Rating & Ulasanmu",
    reviewPlaceholder: "Tulis ulasan singkat ala Steam (opsional)…",
    saveRating: "Simpan Rating",
    reviewsHeading: "Ulasan Pembaca",
    discussionsHeading: "Diskusi & Komentar Chapter",
    allChapters: "Semua",
    chapterFilterPlaceholder: "Filter ch. (mis. 45)",
    commentPlaceholder: "Tulis komentarmu untuk manga atau chapter ini…",
    chapterNumPlaceholder: "No. Chapter (opsional)",
    spoilerLabel: "Tandai Spoiler",
    postComment: "Kirim Komentar",
    spoilerBtn: "Spoiler — ketuk untuk buka",
    signInPrompt: "Masuk dengan Akun GLC (atau pasang dev token) untuk memberi rating & komentar.",
    libraryIntro: "Muat berkas snapshot JSON dari Mihon Sync (diproses 100% lokal di browser, tidak diunggah) untuk melihat statistik baca dan membuka diskusi komunitas.",
    pickSnapshot: "Pilih Snapshot JSON",
    discussBtn: "Buka di Komunitas",
    nsfwBlocked: "Private Vault / NSFW tidak dikirim ke katalog publik",
    statWorks: "Judul",
    statRatings: "Rating",
    statComments: "Komentar",
  },
  en: {
    subtitle: "Self-building canonical catalog, star ratings & chapter discussions — zero chapter hosting.",
    tabCommunity: "Community & Discussions",
    tabLibrary: "Library & Sync Stats",
    signIn: "Sign in with GLC",
    signOut: "Sign out",
    signedIn: "Signed in",
    devTokenPlaceholder: "Local dev bearer token…",
    applyToken: "Use Token",
    searchPlaceholder: "Search canonical manga titles…",
    addTitle: "+ Resolve Title",
    worksHeading: "Canonical Works",
    sortRating: "Top Rated",
    sortDiscussed: "Most Discussed",
    emptyWorks: "No works yet. Titles appear automatically as Mihon Sync readers opt into msync-cloud or via '+ Resolve Title'.",
    rateHeading: "Your Rating & Review",
    reviewPlaceholder: "Write a short Steam-style review (optional)…",
    saveRating: "Save Rating",
    reviewsHeading: "Reader Reviews",
    discussionsHeading: "Chapter Discussions",
    allChapters: "All",
    chapterFilterPlaceholder: "Filter ch. (e.g. 45)",
    commentPlaceholder: "Share your thoughts on this title or chapter…",
    chapterNumPlaceholder: "Chapter # (optional)",
    spoilerLabel: "Mark as Spoiler",
    postComment: "Post Comment",
    spoilerBtn: "Spoiler — click to reveal",
    signInPrompt: "Sign in with GLC Account (or set a local dev token) to rate and comment.",
    libraryIntro: "Load a Mihon Sync JSON snapshot locally in your browser (never uploaded) to view reading stats and jump straight into community discussions.",
    pickSnapshot: "Load Snapshot JSON",
    discussBtn: "Open in Community",
    nsfwBlocked: "Private Vault / NSFW entries are never submitted publicly",
    statWorks: "Works",
    statRatings: "Ratings",
    statComments: "Comments",
  },
} as const;

type Lang = keyof typeof I18N;

function parseSnapshotEntries(raw: unknown): SyncLibraryEntry[] {
  if (!raw || typeof raw !== "object") return [];
  const obj = raw as Record<string, unknown>;
  const list = Array.isArray(obj.mangas)
    ? obj.mangas
    : Array.isArray(obj.library)
      ? obj.library
      : Array.isArray(obj.entries)
        ? obj.entries
        : [];
  const out: SyncLibraryEntry[] = [];
  for (const item of list) {
    if (!item || typeof item !== "object") continue;
    const rec = item as Record<string, unknown>;
    const title = String(rec.title ?? rec.canonicalTitle ?? "").trim();
    if (!title) continue;
    const chapters = Array.isArray(rec.chapters) ? rec.chapters : [];
    const readCount =
      typeof rec.chaptersRead === "number"
        ? rec.chaptersRead
        : chapters.filter((c) => Boolean((c as Record<string, unknown>)?.read)).length;
    out.push({
      title,
      author: typeof rec.author === "string" ? rec.author : undefined,
      chaptersRead: readCount,
      totalChapters: typeof rec.totalChapters === "number" ? rec.totalChapters : chapters.length,
      isNsfw: Boolean(rec.isNsfw || rec.nsfw || rec.profileType === "private_vault"),
      category: typeof rec.category === "string" ? rec.category : undefined,
    });
  }
  return out;
}

export function App() {
  const [lang, setLang] = useState<Lang>("id");
  const [tab, setTab] = useState<"community" | "library">("community");
  const [token, setToken] = useState<string>(() => getStoredToken());
  const [devTokenInput, setDevTokenInput] = useState("");
  const [stats, setStats] = useState<CatalogStats | null>(null);
  const [query, setQuery] = useState("");
  const [sortBy, setSortBy] = useState<"rating" | "comments">("rating");
  const [works, setWorks] = useState<WorkSummary[]>([]);
  const [selected, setSelected] = useState<WorkSummary | null>(null);
  const [reviews, setReviews] = useState<ReviewRecord[]>([]);
  const [comments, setComments] = useState<CommentRecord[]>([]);
  const [chapterFilter, setChapterFilter] = useState("");
  const [revealed, setRevealed] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  // Resolve title inline form
  const [showResolve, setShowResolve] = useState(false);
  const [resolveTitle, setResolveTitle] = useState("");
  const [resolveAuthor, setResolveAuthor] = useState("");

  // Rating & comment forms
  const [stars, setStars] = useState<number>(5);
  const [reviewText, setReviewText] = useState("");
  const [commentBody, setCommentBody] = useState("");
  const [commentChapter, setCommentChapter] = useState("");
  const [commentSpoiler, setCommentSpoiler] = useState(false);

  // Local Sync Snapshot viewer
  const [libraryEntries, setLibraryEntries] = useState<SyncLibraryEntry[]>([]);

  const t = I18N[lang];
  const authHeaders = useMemo<Record<string, string>>(() => {
    const h: Record<string, string> = {};
    if (token) h.Authorization = `Bearer ${token}`;
    return h;
  }, [token]);

  useEffect(() => {
    completeOidcCallbackIfPresent()
      .then((newToken) => {
        if (newToken) setToken(newToken);
      })
      .catch((err: unknown) => {
        setError(err instanceof Error ? err.message : "OIDC callback failed");
      });
  }, []);

  const refreshStats = () => {
    fetch(`${API_BASE}/v1/stats`)
      .then((r) => (r.ok ? r.json() : null))
      .then((data: CatalogStats | null) => {
        if (data) setStats(data);
      })
      .catch(() => {});
  };

  const refreshWorks = (searchQuery = query) => {
    const url = searchQuery.trim()
      ? `${API_BASE}/v1/works?q=${encodeURIComponent(searchQuery.trim())}`
      : `${API_BASE}/v1/works`;
    return fetch(url, { headers: authHeaders })
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((data: { works: WorkSummary[] }) => {
        setWorks(data.works);
        setError(null);
      })
      .catch(() => {
        setError("API offline — start services/api to browse live canonical catalog.");
      });
  };

  useEffect(() => {
    refreshStats();
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void refreshWorks(query);
    }, 120);
    return () => window.clearTimeout(timer);
  }, [query, token]);

  const loadWorkDetails = (work: WorkSummary, chFilter = chapterFilter) => {
    const chParam = chFilter.trim() ? `?chapter=${encodeURIComponent(chFilter.trim())}` : "";
    fetch(`${API_BASE}/v1/works/${work.workId}/comments${chParam}`)
      .then((r) => (r.ok ? r.json() : { comments: [] }))
      .then((data: { comments: CommentRecord[] }) => setComments(data.comments))
      .catch(() => setComments([]));

    fetch(`${API_BASE}/v1/works/${work.workId}/reviews`)
      .then((r) => (r.ok ? r.json() : { reviews: [] }))
      .then((data: { reviews: ReviewRecord[] }) => setReviews(data.reviews))
      .catch(() => setReviews([]));
  };

  useEffect(() => {
    if (!selected) {
      setComments([]);
      setReviews([]);
      return;
    }
    if (selected.userRating) {
      setStars(selected.userRating);
    }
    loadWorkDetails(selected, chapterFilter);
  }, [selected, chapterFilter]);

  const sortedWorks = useMemo(() => {
    const copy = [...works];
    if (sortBy === "comments") {
      copy.sort((a, b) => b.commentCount - a.commentCount || b.averageRating - a.averageRating);
    } else {
      copy.sort((a, b) => b.averageRating - a.averageRating || b.ratingCount - a.ratingCount);
    }
    return copy;
  }, [works, sortBy]);

  async function handleResolveWork(title: string, author?: string) {
    const clean = title.trim();
    if (!clean) return;
    try {
      const res = await fetch(`${API_BASE}/v1/works/resolve`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...authHeaders },
        body: JSON.stringify({
          title: clean,
          author: author?.trim() || null,
          fingerprint: {
            normalizedTitle: clean.toLowerCase(),
            normalizedAuthor: author?.trim().toLowerCase() || null,
          },
        }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const work = (await res.json()) as WorkSummary;
      setSelected(work);
      setTab("community");
      setShowResolve(false);
      setResolveTitle("");
      setResolveAuthor("");
      setStatusMsg(`Resolved: ${work.canonicalTitle}`);
      await refreshWorks(query);
      refreshStats();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to resolve title");
    }
  }

  async function handleRateSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!selected || !token) return;
    try {
      const res = await fetch(`${API_BASE}/v1/works/${selected.workId}/rating`, {
        method: "PUT",
        headers: { "Content-Type": "application/json", ...authHeaders },
        body: JSON.stringify({
          stars,
          review: reviewText.trim() || null,
        }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const updated = (await res.json()) as WorkSummary;
      setSelected(updated);
      setReviewText("");
      setStatusMsg(`Saved ★ ${stars}`);
      await refreshWorks(query);
      loadWorkDetails(updated, chapterFilter);
      refreshStats();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to save rating");
    }
  }

  async function handleCommentSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!selected || !token || !commentBody.trim()) return;
    const parsedCh = commentChapter.trim() ? Number(commentChapter.trim()) : null;
    try {
      const res = await fetch(`${API_BASE}/v1/works/${selected.workId}/comments`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...authHeaders },
        body: JSON.stringify({
          body: commentBody.trim(),
          chapterNumber: parsedCh != null && Number.isFinite(parsedCh) ? parsedCh : null,
          isSpoiler: commentSpoiler,
        }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      setCommentBody("");
      setCommentChapter("");
      setCommentSpoiler(false);
      setStatusMsg("Comment posted");
      await refreshWorks(query);
      loadWorkDetails(selected, chapterFilter);
      refreshStats();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to post comment");
    }
  }

  function handleSnapshotFile(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      try {
        const parsed = JSON.parse(String(reader.result || "{}")) as unknown;
        setLibraryEntries(parseSnapshotEntries(parsed));
        setError(null);
      } catch {
        setError("Invalid JSON snapshot file.");
      }
    };
    reader.readAsText(file);
  }

  const totalReadChapters = useMemo(
    () => libraryEntries.reduce((acc, item) => acc + item.chaptersRead, 0),
    [libraryEntries],
  );

  return (
    <div className="shell">
      <header className="header">
        <div>
          <div className="brand-row">
            <h1>MSync Cloud</h1>
            {stats && (
              <span className="pill">
                {stats.workCount} {t.statWorks} · {stats.ratingCount} {t.statRatings} ·{" "}
                {stats.commentCount} {t.statComments}
              </span>
            )}
          </div>
          <p className="subtitle">{t.subtitle}</p>
        </div>

        <div className="header-actions">
          <button
            className="btn-ghost"
            onClick={() => setLang((prev) => (prev === "id" ? "en" : "id"))}
          >
            {lang.toUpperCase()}
          </button>
          {token ? (
            <button
              className="btn-ghost"
              onClick={() => {
                clearSession();
                setToken("");
              }}
            >
              {t.signedIn} · {t.signOut}
            </button>
          ) : isOidcConfigured() ? (
            <button className="btn-primary" onClick={() => void startOidcLogin()}>
              {t.signIn}
            </button>
          ) : (
            <form
              className="inline-form"
              onSubmit={(e) => {
                e.preventDefault();
                setStoredToken(devTokenInput);
                setToken(devTokenInput.trim());
                setDevTokenInput("");
              }}
            >
              <input
                className="input-sm"
                type="password"
                value={devTokenInput}
                onChange={(e) => setDevTokenInput(e.target.value)}
                placeholder={t.devTokenPlaceholder}
              />
              <button className="btn-primary" type="submit">
                {t.applyToken}
              </button>
            </form>
          )}
        </div>
      </header>

      <nav className="tabs">
        <button
          className={tab === "community" ? "tab active" : "tab"}
          onClick={() => setTab("community")}
        >
          {t.tabCommunity}
        </button>
        <button
          className={tab === "library" ? "tab active" : "tab"}
          onClick={() => setTab("library")}
        >
          {t.tabLibrary} ({libraryEntries.length})
        </button>
      </nav>

      {error && <div className="notice">{error}</div>}
      {statusMsg && <div className="notice success">{statusMsg}</div>}

      {tab === "community" ? (
        <>
          <div className="toolbar">
            <input
              className="search"
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t.searchPlaceholder}
            />
            <div className="toolbar-right">
              <button
                className={sortBy === "rating" ? "chip active" : "chip"}
                onClick={() => setSortBy("rating")}
              >
                {t.sortRating}
              </button>
              <button
                className={sortBy === "comments" ? "chip active" : "chip"}
                onClick={() => setSortBy("comments")}
              >
                {t.sortDiscussed}
              </button>
              <button className="btn-primary" onClick={() => setShowResolve((s) => !s)}>
                {t.addTitle}
              </button>
            </div>
          </div>

          {showResolve && (
            <form
              className="panel resolve-box"
              onSubmit={(e) => {
                e.preventDefault();
                void handleResolveWork(resolveTitle, resolveAuthor);
              }}
            >
              <input
                className="input"
                value={resolveTitle}
                onChange={(e) => setResolveTitle(e.target.value)}
                placeholder="Canonical title (e.g. Solo Leveling)"
                required
              />
              <input
                className="input"
                value={resolveAuthor}
                onChange={(e) => setResolveAuthor(e.target.value)}
                placeholder="Author (optional)"
              />
              <button className="btn-primary" type="submit">
                Resolve
              </button>
            </form>
          )}

          <main className="grid">
            <section className="panel">
              <h2>
                {t.worksHeading} ({sortedWorks.length})
              </h2>
              {sortedWorks.length === 0 ? (
                <p className="muted">{t.emptyWorks}</p>
              ) : (
                <ul className="work-list">
                  {sortedWorks.map((w) => (
                    <li
                      key={w.workId}
                      className={selected?.workId === w.workId ? "work-item active" : "work-item"}
                      onClick={() => setSelected(w)}
                    >
                      <strong>{w.canonicalTitle}</strong>
                      <span className="meta">
                        ★ {w.averageRating.toFixed(1)} ({w.ratingCount}) · {w.commentCount}{" "}
                        {t.statComments.toLowerCase()}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </section>

            <section className="panel">
              <h2>{selected ? selected.canonicalTitle : t.worksHeading}</h2>
              {selected ? (
                <>
                  <p className="meta">
                    ID: <code>{selected.workId}</code> · ★ {selected.averageRating.toFixed(1)} (
                    {selected.ratingCount})
                  </p>

                  <div className="divider" />
                  <h3>{t.rateHeading}</h3>
                  {token ? (
                    <form className="stack" onSubmit={(e) => void handleRateSubmit(e)}>
                      <div className="star-row">
                        {[1, 2, 3, 4, 5].map((n) => (
                          <button
                            key={n}
                            type="button"
                            className={n <= stars ? "star-btn active" : "star-btn"}
                            onClick={() => setStars(n)}
                          >
                            ★
                          </button>
                        ))}
                        <span className="meta">{stars} / 5</span>
                      </div>
                      <textarea
                        className="input"
                        rows={2}
                        value={reviewText}
                        onChange={(e) => setReviewText(e.target.value)}
                        placeholder={t.reviewPlaceholder}
                      />
                      <button className="btn-primary" type="submit">
                        {t.saveRating}
                      </button>
                    </form>
                  ) : (
                    <p className="muted">{t.signInPrompt}</p>
                  )}

                  {reviews.length > 0 && (
                    <>
                      <div className="divider" />
                      <h3>{t.reviewsHeading}</h3>
                      <ul className="comment-list">
                        {reviews.map((r, i) => (
                          <li key={`${r.authorHandle}-${i}`} className="comment-card">
                            <div className="comment-head">
                              <strong>{r.authorHandle}</strong>
                              <span className="pill">{"★".repeat(r.stars)}</span>
                            </div>
                            <p>{r.review}</p>
                          </li>
                        ))}
                      </ul>
                    </>
                  )}

                  <div className="divider" />
                  <div className="section-head">
                    <h3>{t.discussionsHeading}</h3>
                    <input
                      className="input-sm"
                      type="text"
                      value={chapterFilter}
                      onChange={(e) => setChapterFilter(e.target.value)}
                      placeholder={t.chapterFilterPlaceholder}
                    />
                  </div>

                  {token && (
                    <form className="stack" onSubmit={(e) => void handleCommentSubmit(e)}>
                      <textarea
                        className="input"
                        rows={2}
                        value={commentBody}
                        onChange={(e) => setCommentBody(e.target.value)}
                        placeholder={t.commentPlaceholder}
                        required
                      />
                      <div className="inline-form">
                        <input
                          className="input-sm"
                          type="number"
                          step="0.1"
                          value={commentChapter}
                          onChange={(e) => setCommentChapter(e.target.value)}
                          placeholder={t.chapterNumPlaceholder}
                        />
                        <label className="checkbox-label">
                          <input
                            type="checkbox"
                            checked={commentSpoiler}
                            onChange={(e) => setCommentSpoiler(e.target.checked)}
                          />
                          {t.spoilerLabel}
                        </label>
                        <button className="btn-primary" type="submit">
                          {t.postComment}
                        </button>
                      </div>
                    </form>
                  )}

                  {comments.length === 0 ? (
                    <p className="muted">—</p>
                  ) : (
                    <ul className="comment-list">
                      {comments.map((c) => {
                        const isHidden = c.isSpoiler && !revealed[c.id];
                        return (
                          <li key={c.id} className="comment-card">
                            <div className="comment-head">
                              <strong>{c.authorHandle}</strong>
                              {c.chapterNumber != null && (
                                <span className="pill">Ch. {c.chapterNumber}</span>
                              )}
                            </div>
                            {isHidden ? (
                              <button
                                className="spoiler-btn"
                                onClick={() =>
                                  setRevealed((prev) => ({ ...prev, [c.id]: true }))
                                }
                              >
                                {t.spoilerBtn}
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
                <p className="muted">{t.emptyWorks}</p>
              )}
            </section>
          </main>
        </>
      ) : (
        <section className="panel">
          <h2>{t.tabLibrary}</h2>
          <p className="muted">{t.libraryIntro}</p>
          <div className="toolbar">
            <label className="btn-primary file-btn">
              {t.pickSnapshot}
              <input type="file" accept="application/json" onChange={handleSnapshotFile} hidden />
            </label>
            {libraryEntries.length > 0 && (
              <span className="pill">
                {libraryEntries.length} titles · {totalReadChapters} chapters read
              </span>
            )}
          </div>
          <ul className="work-list">
            {libraryEntries.map((entry, idx) => (
              <li key={`${entry.title}-${idx}`} className="work-item library-row">
                <div>
                  <strong>{entry.title}</strong>
                  <div className="meta">
                    {entry.author ? `${entry.author} · ` : ""}
                    {entry.chaptersRead} / {entry.totalChapters} ch.
                    {entry.category ? ` · ${entry.category}` : ""}
                  </div>
                </div>
                {entry.isNsfw ? (
                  <span className="meta">{t.nsfwBlocked}</span>
                ) : (
                  <button
                    className="btn-ghost"
                    onClick={() => void handleResolveWork(entry.title, entry.author)}
                  >
                    {t.discussBtn}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
