import type { SyncLibraryEntry } from "../lib/snapshot";

interface LibraryTabProps {
  title: string;
  intro: string;
  pickSnapshotLabel: string;
  discussLabel: string;
  nsfwBlockedLabel: string;
  entries: SyncLibraryEntry[];
  totalReadChapters: number;
  onSelectFile: (file: File) => void;
  onResolveWork: (title: string, author?: string) => void;
}

export function LibraryTab({
  title,
  intro,
  pickSnapshotLabel,
  discussLabel,
  nsfwBlockedLabel,
  entries,
  totalReadChapters,
  onSelectFile,
  onResolveWork,
}: LibraryTabProps) {
  return (
    <section className="panel">
      <h2>{title}</h2>
      <p className="muted">{intro}</p>
      <div className="toolbar">
        <label className="btn-primary file-btn">
          {pickSnapshotLabel}
          <input
            type="file"
            accept=".json,.jsonl,.gz,application/json,application/gzip"
            onChange={(e) => {
              const file = e.target.files?.[0];
              if (file) onSelectFile(file);
            }}
            hidden
          />
        </label>
        {entries.length > 0 && (
          <span className="pill">
            {entries.length} titles · {totalReadChapters} chapters read
          </span>
        )}
      </div>
      <ul className="work-list">
        {entries.map((entry, idx) => (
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
              <span className="meta">{nsfwBlockedLabel}</span>
            ) : (
              <button
                className="btn-ghost"
                onClick={() => onResolveWork(entry.title, entry.author)}
              >
                {discussLabel}
              </button>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
