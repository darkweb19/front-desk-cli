import { ArrowLeft, Search, SlidersHorizontal } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import {
  api,
  errorText,
  sameShift,
  shiftName,
  type HistoryDetail,
  type HistoryFilters,
  type HistoryPage,
  type Shift,
} from "../api";
import { Modal } from "./Modal";

const initialFilters: HistoryFilters = {
  text: "",
  from: "",
  through: "",
  code: "",
  publication: "any",
};

export function History() {
  const [filters, setFilters] = useState<HistoryFilters>(initialFilters);
  const [applied, setApplied] = useState<HistoryFilters>(initialFilters);
  const [page, setPage] = useState<HistoryPage | null>(null);
  const [detail, setDetail] = useState<HistoryDetail | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [searched, setSearched] = useState(false);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const update = (field: keyof HistoryFilters, value: string) =>
    setFilters((previous) => ({ ...previous, [field]: value }));

  async function search(query: HistoryFilters, offset: number) {
    setBusy(true);
    setError("");
    try {
      const result = await api.searchHistory(query, offset);
      setPage(result);
      setApplied(query);
      setDetail(null);
      setSearched(true);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    void search(initialFilters, 0);
  }, []);
  async function select(shift: Shift) {
    setBusy(true);
    setError("");
    try {
      setDetail(await api.historyDetail(shift));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }
  function submit(event: FormEvent) {
    event.preventDefault();
    setFiltersOpen(false);
    void search(filters, 0);
  }
  return (
    <>
      <header className="page-heading">
        <div>
          <h1>History</h1>
          <p>Search past shifts and review their records.</p>
        </div>
        <button className="button" onClick={() => setFiltersOpen(true)}>
          <SlidersHorizontal size={16} /> Search & filters
        </button>
      </header>
      {filtersOpen && <Modal title="Search history" onClose={() => setFiltersOpen(false)}>
      <form className="modal-form history-filters" onSubmit={submit}>
        <label className="field history-search">
          <span>Search text</span>
          <input
            value={filters.text}
            onChange={(event) => update("text", event.target.value)}
            placeholder="Activity or note text"
          />
        </label>
        <label className="field">
          <span>From</span>
          <input
            type="date"
            value={filters.from}
            onChange={(event) => update("from", event.target.value)}
          />
        </label>
        <label className="field">
          <span>Through</span>
          <input
            type="date"
            value={filters.through}
            onChange={(event) => update("through", event.target.value)}
          />
        </label>
        <label className="field history-code">
          <span>Shift code</span>
          <input
            value={filters.code}
            onChange={(event) => update("code", event.target.value)}
            inputMode="numeric"
            maxLength={1}
            placeholder="Any"
          />
        </label>
        <label className="field">
          <span>Publication</span>
          <select
            value={filters.publication}
            onChange={(event) => update("publication", event.target.value)}
          >
            <option value="any">Any status</option>
            <option value="no_jobs">No jobs</option>
            <option value="pending">Pending</option>
            <option value="published">Published</option>
          </select>
        </label>
        <div className="modal-actions history-filter-actions">
          <button type="button" className="button" onClick={() => setFiltersOpen(false)}>Cancel</button>
          <button className="button primary" disabled={busy}>
            <Search size={16} /> Search
          </button>
        </div>
      </form>
      </Modal>}
      {error && (
        <div className="operation-status has-error" role="alert">
          {error}
        </div>
      )}
      <div className={`history-layout ${detail ? "has-detail" : ""}`}>
        <section className="history-results">
          <div className="section-heading">
            <div>
              <h2>Shifts</h2>
              <p>Select a shift to view details.</p>
            </div>
          </div>
          {page?.rows.length ? (
            <ul>
              {page.rows.map((row) => (
                <li key={`${row.shift.date}/${row.shift.code}`}>
                  <button
                    className={`history-row ${detail && sameShift(detail.shift, row.shift) ? "selected" : ""}`}
                    onClick={() => void select(row.shift)}
                    disabled={busy}
                  >
                    <strong>{shiftName(row.shift)}</strong>
                    <span>
                      {row.activityCount}{" "}
                      {row.activityCount === 1 ? "activity" : "activities"} ·{" "}
                      {row.noteCount} {row.noteCount === 1 ? "note" : "notes"}
                    </span>
                    <small>
                      {row.publicationCount
                        ? `${row.publishedCount} published of ${row.publicationCount} jobs`
                        : "No publication jobs"}
                    </small>
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <div className="empty-state compact">
              <h3>
                {busy
                  ? "Searching…"
                  : searched
                    ? "No shifts found"
                    : "Search history"}
              </h3>
              <p>Try a different search or date range.</p>
            </div>
          )}
          <div className="pagination">
            <button
              className="button small"
              disabled={busy || !page || page.offset === 0}
              onClick={() =>
                void search(applied, Math.max(0, (page?.offset ?? 0) - 6))
              }
            >
              Previous
            </button>
            <span>
              {page && page.rows.length
                ? `${page.offset + 1}–${page.offset + page.rows.length}`
                : ""}
            </span>
            <button
              className="button small"
              disabled={busy || !page?.hasMore}
              onClick={() => void search(applied, (page?.offset ?? 0) + 6)}
            >
              Next
            </button>
          </div>
        </section>
        <section className="history-detail">
          <button className="button small history-back" onClick={() => setDetail(null)}>
            <ArrowLeft size={15} /> Back to shifts
          </button>
          <div className="section-heading">
            <div>
              <h2>{detail ? shiftName(detail.shift) : "Shift details"}</h2>
              <p>
                {detail
                  ? "Saved records for this shift."
                  : "Select a shift from the results."}
              </p>
            </div>
          </div>
          {detail && (
            <>
              <h3>Activities</h3>
              {detail.activities.length ? (
                <ul className="detail-list">
                  {detail.activities.map((activity) => (
                    <li key={activity.id}>
                      <time>{activity.time}</time>
                      <span>{activity.message}</span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="muted">No activities.</p>
              )}
              <h3>Handover notes</h3>
              {detail.notes.length ? (
                <ul className="detail-list notes">
                  {detail.notes.map((note) => (
                    <li key={note.id}>{note.message}</li>
                  ))}
                </ul>
              ) : (
                <p className="muted">No handover notes.</p>
              )}
              <h3>Publication jobs</h3>
              {detail.publications.length ? (
                <ul className="detail-list notes">
                  {detail.publications.map((job) => (
                    <li key={job.id}>
                      {job.fileName}{" "}
                      <span className="muted">— {job.stage}</span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="muted">No publication jobs.</p>
              )}
            </>
          )}
        </section>
      </div>
    </>
  );
}
