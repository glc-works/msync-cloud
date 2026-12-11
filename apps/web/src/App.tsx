import { useEffect, useMemo, useState } from "react";
import {
  clearSession,
  completeOidcCallbackIfPresent,
  getStoredToken,
  isOidcConfigured,
  setStoredToken,
  startOidcLogin,
} from "./oidc";
import {
  CommunityDetail,
  type CommentRecord,
  type ReviewRecord,
  type WorkSummary,
} from "./components/CommunityDetail";
import { LibraryTab } from "./components/LibraryTab";
import { parseSnapshotBytes, type SyncLibraryEntry } from "./lib/snapshot";

interface CatalogStats {
  workCount: number;
  ratingCount: number;
  commentCount: number;
  storageBackend: string;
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
    emptyWorks:
      "Belum ada judul. Judul otomatis muncul saat pembaca Mihon Sync mengaktifkan msync-cloud atau klik '+ Resolve Judul'.",
    rateHeading: "Rating & Ulasanmu",
    reviewPlaceholder: "Tulis ulasan singkat ala Steam (opsional)…",
    saveRating: "Simpan Rating",
    reviewsHeading: "Ulasan Pembaca",
    discussionsHeading: "Diskusi & Komentar Chapter",
    chapterFilterPlaceholder: "Filter ch. (mis. 45)",
    commentPlaceholder: "Tulis komentarmu untuk manga atau chapter ini…",
    chapterNumPlaceholder: "No. Chapter (opsional)",
    spoilerLabel: "Tandai Spoiler",
    postComment: "Kirim Komentar",
    spoilerBtn: "Spoiler — ketuk untuk buka",
    signInPrompt: "Masuk dengan Akun GLC (atau pasang dev token) untuk memberi rating & komentar.",
    libraryIntro:
      "Muat berkas snapshot Sync v1 (.jsonl.gz / .jsonl / .json) dari Mihon Sync atau MSync secara 100% lokal di browser (tidak diunggah) untuk melihat statistik baca dan membuka diskusi komunitas.",
    pickSnapshot: "Pilih Snapshot Sync (.jsonl.gz / .json)",
    discussBtn: "Buka di Komunitas",
    nsfwBlocked: "Private Vault / NSFW tidak dikirim ke katalog publik",
    statWorks: "Judul",
    statRatings: "Rating",
    statComments: "Komentar",
  },
  en: {
    subtitle:
      "Self-building canonical catalog, star ratings & chapter discussions — zero chapter hosting.",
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
    emptyWorks:
      "No works yet. Titles appear automatically as Mihon Sync readers opt into msync-cloud or via '+ Resolve Title'.",
    rateHeading: "Your Rating & Review",
    reviewPlaceholder: "Write a short Steam-style review (optional)…",
    saveRating: "Save Rating",
    reviewsHeading: "Reader Reviews",
    discussionsHeading: "Chapter Discussions",
    chapterFilterPlaceholder: "Filter ch. (e.g. 45)",
    commentPlaceholder: "Share your thoughts on this title or chapter…",
    chapterNumPlaceholder: "Chapter # (optional)",
    spoilerLabel: "Mark as Spoiler",
    postComment: "Post Comment",
    spoilerBtn: "Spoiler — click to reveal",
    signInPrompt: "Sign in with GLC Account (or set a local dev token) to rate and comment.",
    libraryIntro:
      "Load a Sync v1 snapshot (.jsonl.gz / .jsonl / .json) from Mihon Sync or MSync locally in your browser (never uploaded) to view reading stats and jump straight into community discussions.",
    pickSnapshot: "Load Sync Snapshot (.jsonl.gz / .json)",
    discussBtn: "Open in Community",
    nsfwBlocked: "Private Vault / NSFW entries are never submitted publicly",
    statWorks: "Works",
    statRatings: "Ratings",
    statComments: "Comments",
  },
} as const;

type Lang = keyof typeof I18N;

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

  const [showResolve, setShowResolve] = useState(false);
  const [resolveTitle, setResolveTitle] = useState("");
  const [resolveAuthor, setResolveAuthor] = useState("");

  const [stars, setStars] = useState<number>(5);
  const [reviewText, setReviewText] = useState("");
  const [commentBody, setCommentBody] = useState("");
  const [commentChapter, setCommentChapter] = useState("");
  const [commentSpoiler, setCommentSpoiler] = useState(false);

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

  const refreshStats = (signal?: AbortSignal) => {
    fetch(`${API_BASE}/v1/stats`, { signal })
      .then((r) => (r.ok ? r.json() : null))
      .then((data: CatalogStats | null) => {
        if (data) setStats(data);
      })
      .catch(() => {});
  };

  const refreshWorks = (searchQuery = query, signal?: AbortSignal) => {
    const url = searchQuery.trim()
      ? `${API_BASE}/v1/works?q=${encodeURIComponent(searchQuery.trim())}`
      : `${API_BASE}/v1/works`;
    return fetch(url, { headers: authHeaders, signal })
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((data: { works: WorkSummary[] }) => {
        setWorks(data.works);
        setError(null);
      })
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === "AbortError") return;
        setError("API offline — start services/api to browse live canonical catalog.");
      });
  };

  useEffect(() => {
    const controller = new AbortController();
    refreshStats(controller.signal);
    return () => controller.abort();
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      void refreshWorks(query, controller.signal);
    }, 120);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [query, token]);

  const loadWorkDetails = (work: WorkSummary, chFilter = chapterFilter, signal?: AbortSignal) => {
    const safeId = encodeURIComponent(work.workId);
    const chParam = chFilter.trim() ? `?chapter=${encodeURIComponent(chFilter.trim())}` : "";
    fetch(`${API_BASE}/v1/works/${safeId}/comments${chParam}`, { signal })
      .then((r) => (r.ok ? r.json() : { comments: [] }))
      .then((data: { comments: CommentRecord[] }) => setComments(data.comments))
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === "AbortError") return;
        setComments([]);
      });

    fetch(`${API_BASE}/v1/works/${safeId}/reviews`, { signal })
      .then((r) => (r.ok ? r.json() : { reviews: [] }))
      .then((data: { reviews: ReviewRecord[] }) => setReviews(data.reviews))
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === "AbortError") return;
        setReviews([]);
      });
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
    const controller = new AbortController();
    loadWorkDetails(selected, chapterFilter, controller.signal);
    return () => controller.abort();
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
      const safeId = encodeURIComponent(selected.workId);
      const res = await fetch(`${API_BASE}/v1/works/${safeId}/rating`, {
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
      const safeId = encodeURIComponent(selected.workId);
      const res = await fetch(`${API_BASE}/v1/works/${safeId}/comments`, {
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

  async function handleSnapshotFile(file: File) {
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      const entries = await parseSnapshotBytes(buf);
      setLibraryEntries(entries);
      setError(null);
    } catch {
      setError("Invalid Sync snapshot file (.jsonl.gz, .jsonl, or .json).");
    }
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

            <CommunityDetail
              selected={selected}
              token={token}
              stars={stars}
              setStars={setStars}
              reviewText={reviewText}
              setReviewText={setReviewText}
              reviews={reviews}
              comments={comments}
              chapterFilter={chapterFilter}
              setChapterFilter={setChapterFilter}
              commentBody={commentBody}
              setCommentBody={setCommentBody}
              commentChapter={commentChapter}
              setCommentChapter={setCommentChapter}
              commentSpoiler={commentSpoiler}
              setCommentSpoiler={setCommentSpoiler}
              revealed={revealed}
              onReveal={(id) => setRevealed((prev) => ({ ...prev, [id]: true }))}
              onRateSubmit={(e) => void handleRateSubmit(e)}
              onCommentSubmit={(e) => void handleCommentSubmit(e)}
              labels={t}
            />
          </main>
        </>
      ) : (
        <LibraryTab
          title={t.tabLibrary}
          intro={t.libraryIntro}
          pickSnapshotLabel={t.pickSnapshot}
          discussLabel={t.discussBtn}
          nsfwBlockedLabel={t.nsfwBlocked}
          entries={libraryEntries}
          totalReadChapters={totalReadChapters}
          onSelectFile={(file) => void handleSnapshotFile(file)}
          onResolveWork={(title, author) => void handleResolveWork(title, author)}
        />
      )}
    </div>
  );
}
