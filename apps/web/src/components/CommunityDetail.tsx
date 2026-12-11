import React from "react";

export interface WorkSummary {
  workId: string;
  canonicalTitle: string;
  averageRating: number;
  ratingCount: number;
  commentCount: number;
  userRating?: number | null;
}

export interface ReviewRecord {
  workId: string;
  authorHandle: string;
  stars: number;
  review: string;
  updatedAtMs: number;
}

export interface CommentRecord {
  id: string;
  workId: string;
  chapterNumber?: number | null;
  authorHandle: string;
  body: string;
  isSpoiler: boolean;
  createdAtMs: number;
}

interface CommunityDetailProps {
  selected: WorkSummary | null;
  token: string;
  stars: number;
  setStars: (n: number) => void;
  reviewText: string;
  setReviewText: (v: string) => void;
  reviews: ReviewRecord[];
  comments: CommentRecord[];
  chapterFilter: string;
  setChapterFilter: (v: string) => void;
  commentBody: string;
  setCommentBody: (v: string) => void;
  commentChapter: string;
  setCommentChapter: (v: string) => void;
  commentSpoiler: boolean;
  setCommentSpoiler: (v: boolean) => void;
  revealed: Record<string, boolean>;
  onReveal: (id: string) => void;
  onRateSubmit: (e: React.FormEvent) => void;
  onCommentSubmit: (e: React.FormEvent) => void;
  labels: {
    worksHeading: string;
    emptyWorks: string;
    rateHeading: string;
    reviewPlaceholder: string;
    saveRating: string;
    signInPrompt: string;
    reviewsHeading: string;
    discussionsHeading: string;
    chapterFilterPlaceholder: string;
    commentPlaceholder: string;
    chapterNumPlaceholder: string;
    spoilerLabel: string;
    postComment: string;
    spoilerBtn: string;
  };
}

export function CommunityDetail({
  selected,
  token,
  stars,
  setStars,
  reviewText,
  setReviewText,
  reviews,
  comments,
  chapterFilter,
  setChapterFilter,
  commentBody,
  setCommentBody,
  commentChapter,
  setCommentChapter,
  commentSpoiler,
  setCommentSpoiler,
  revealed,
  onReveal,
  onRateSubmit,
  onCommentSubmit,
  labels,
}: CommunityDetailProps) {
  return (
    <section className="panel">
      <h2>{selected ? selected.canonicalTitle : labels.worksHeading}</h2>
      {selected ? (
        <>
          <p className="meta">
            ID: <code>{selected.workId}</code> · ★ {selected.averageRating.toFixed(1)} (
            {selected.ratingCount})
          </p>

          <div className="divider" />
          <h3>{labels.rateHeading}</h3>
          {token ? (
            <form className="stack" onSubmit={onRateSubmit}>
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
                placeholder={labels.reviewPlaceholder}
              />
              <button className="btn-primary" type="submit">
                {labels.saveRating}
              </button>
            </form>
          ) : (
            <p className="muted">{labels.signInPrompt}</p>
          )}

          {reviews.length > 0 && (
            <>
              <div className="divider" />
              <h3>{labels.reviewsHeading}</h3>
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
            <h3>{labels.discussionsHeading}</h3>
            <input
              className="input-sm"
              type="text"
              value={chapterFilter}
              onChange={(e) => setChapterFilter(e.target.value)}
              placeholder={labels.chapterFilterPlaceholder}
            />
          </div>

          {token && (
            <form className="stack" onSubmit={onCommentSubmit}>
              <textarea
                className="input"
                rows={2}
                value={commentBody}
                onChange={(e) => setCommentBody(e.target.value)}
                placeholder={labels.commentPlaceholder}
                required
              />
              <div className="inline-form">
                <input
                  className="input-sm"
                  type="number"
                  step="0.1"
                  value={commentChapter}
                  onChange={(e) => setCommentChapter(e.target.value)}
                  placeholder={labels.chapterNumPlaceholder}
                />
                <label className="checkbox-label">
                  <input
                    type="checkbox"
                    checked={commentSpoiler}
                    onChange={(e) => setCommentSpoiler(e.target.checked)}
                  />
                  {labels.spoilerLabel}
                </label>
                <button className="btn-primary" type="submit">
                  {labels.postComment}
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
                      <button className="spoiler-btn" onClick={() => onReveal(c.id)}>
                        {labels.spoilerBtn}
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
        <p className="muted">{labels.emptyWorks}</p>
      )}
    </section>
  );
}
