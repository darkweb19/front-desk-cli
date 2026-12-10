import {
  ArrowLeft,
  FileDown,
  FileSearch,
  MoreHorizontal,
  Search,
  Send,
  SlidersHorizontal,
} from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import {
  api,
  errorText,
  sameShift,
  shiftName,
  type HistoryDetail,
  type HistoryFilters,
  type HistoryPage,
  type HistoryRow,
  type Shift,
} from "../api";
import { Modal } from "./Modal";
import { PaginatedList } from "./PaginatedList";
import { PathField } from "./Fields";
import { LocalReportImport } from "./LocalReportImport";

interface HistoryMenuState {
  shift: Shift;
  importedOnly: boolean;
  left: number;
  top: number;
  opener: HTMLElement | null;
}

interface ActionFeedback {
  message: string;
  error: boolean;
}

const initialFilters: HistoryFilters = {
  text: "",
  from: "",
  through: "",
  code: "",
  publication: "any",
};

function isImportedOnly(row: HistoryRow) {
  return row.importedCount > 0 && row.activityCount === 0 && row.noteCount === 0;
}

export function History() {
  const [filters, setFilters] = useState<HistoryFilters>(initialFilters);
  const [applied, setApplied] = useState<HistoryFilters>(initialFilters);
  const [page, setPage] = useState<HistoryPage | null>(null);
  const [detail, setDetail] = useState<HistoryDetail | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [searched, setSearched] = useState(false);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [searchVersion, setSearchVersion] = useState(0);
  const [menu, setMenu] = useState<HistoryMenuState | null>(null);
  const [exportShift, setExportShift] = useState<Shift | null>(null);
  const [exportFolder, setExportFolder] = useState("");
  const [publishShift, setPublishShift] = useState<Shift | null>(null);
  const [reportsFolder, setReportsFolder] = useState("");
  const [archiveFolder, setArchiveFolder] = useState("");
  const [destinationMessage, setDestinationMessage] = useState("");
  const [destinationError, setDestinationError] = useState("");
  const [defaultsLoading, setDefaultsLoading] = useState(false);
  const [status, setStatus] = useState("");
  const [actionFeedback, setActionFeedback] = useState<ActionFeedback | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const detailHeadingRef = useRef<HTMLHeadingElement>(null);
  const filtersApplied = Boolean(
    applied.text || applied.from || applied.through || applied.code || applied.publication !== "any",
  );
  const update = (field: keyof HistoryFilters, value: string) =>
    setFilters((previous) => ({ ...previous, [field]: value }));

  function openMenuAt(
    shift: Shift,
    left: number,
    top: number,
    opener: HTMLElement | null,
    importedOnly: boolean,
  ) {
    // Coordinates from pointer events and getBoundingClientRect are in the
    // visual viewport, while a menu inside the CSS-zoomed app is positioned in
    // its unscaled layout space. Normalize both before clamping so a menu
    // opened near the right or bottom edge stays reachable at larger sizes.
    const scale = Number.parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue("--frontdesk-ui-scale"),
    ) || 1;
    const viewportWidth = window.innerWidth / scale;
    const viewportHeight = window.innerHeight / scale;
    const menuWidth = 252;
    const menuHeight = importedOnly ? 176 : 112;
    setMenu({
      shift,
      importedOnly,
      left: Math.min(Math.max(8, left / scale), Math.max(8, viewportWidth - menuWidth - 8)),
      top: Math.min(Math.max(8, top / scale), Math.max(8, viewportHeight - menuHeight - 8)),
      opener,
    });
  }

  function openContextMenu(
    event: ReactMouseEvent<HTMLElement>,
    shift: Shift,
    opener: HTMLElement,
    importedOnly: boolean,
  ) {
    event.preventDefault();
    event.stopPropagation();
    openMenuAt(shift, event.clientX, event.clientY, opener, importedOnly);
  }

  function openKeyboardMenu(
    event: ReactKeyboardEvent<HTMLElement>,
    shift: Shift,
    opener: HTMLElement,
    importedOnly: boolean,
  ) {
    if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) {
      return;
    }
    event.preventDefault();
    const bounds = opener.getBoundingClientRect();
    openMenuAt(shift, bounds.left + 12, bounds.bottom - 4, opener, importedOnly);
  }

  function closeMenu(restoreFocus = true) {
    const opener = menu?.opener;
    setMenu(null);
    if (restoreFocus && opener) {
      window.requestAnimationFrame(() => {
        if (opener.isConnected) opener.focus();
      });
    }
  }

  useEffect(() => {
    if (!menu) return;
    const focusFirstItem = window.requestAnimationFrame(() => {
      menuRef.current?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    });
    function closeOnPointerDown(event: PointerEvent) {
      if (!menuRef.current?.contains(event.target as Node)) closeMenu();
    }
    function navigateMenu(event: KeyboardEvent) {
      const items = Array.from(
        menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [],
      );
      if (event.key === "Escape") {
        event.preventDefault();
        closeMenu();
        return;
      }
      if (!items.length || !["ArrowDown", "ArrowUp"].includes(event.key)) return;
      event.preventDefault();
      const current = items.indexOf(document.activeElement as HTMLButtonElement);
      const delta = event.key === "ArrowDown" ? 1 : -1;
      items[(current + delta + items.length) % items.length]?.focus();
    }
    document.addEventListener("pointerdown", closeOnPointerDown);
    document.addEventListener("keydown", navigateMenu);
    return () => {
      window.cancelAnimationFrame(focusFirstItem);
      document.removeEventListener("pointerdown", closeOnPointerDown);
      document.removeEventListener("keydown", navigateMenu);
    };
  }, [menu]);

  function openExport(shift: Shift) {
    setMenu(null);
    setExportFolder("");
    setActionFeedback(null);
    setError("");
    setStatus("");
    setExportShift(shift);
  }

  function openPublish(shift: Shift) {
    setMenu(null);
    setReportsFolder("");
    setArchiveFolder("");
    setDestinationMessage("");
    setDestinationError("");
    setActionFeedback(null);
    setError("");
    setStatus("");
    setPublishShift(shift);
  }

  useEffect(() => {
    if (!publishShift) return;
    let cancelled = false;
    setDefaultsLoading(true);
    void api
      .publicationDefaults()
      .then((defaults) => {
        if (cancelled) return;
        setReportsFolder(defaults.reportsFolder ?? "");
        setArchiveFolder(defaults.archiveFolder);
        if (defaults.reportsFolder) {
          setDestinationMessage("Shared Dropbox destination found automatically.");
        } else {
          setDestinationMessage("Choose the synced Dropbox Daily Reports folder below.");
          setDestinationError(
            defaults.discoveryError ?? "Choose a Reports folder to continue.",
          );
        }
      })
      .catch((err) => {
        if (cancelled) return;
        setDestinationMessage("Choose the synced Dropbox Daily Reports folder below.");
        setDestinationError(errorText(err));
      })
      .finally(() => {
        if (!cancelled) setDefaultsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [publishShift]);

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

  async function showImportedShift(result: { shift: Shift; imported: boolean }) {
    setImportOpen(false);
    setBusy(true);
    setError("");
    const outcome = result.imported ? "Report text imported" : "This report was already imported";
    setStatus(`${outcome}. Loading its shift…`);
    const query: HistoryFilters = {
      ...initialFilters,
      from: result.shift.date,
      through: result.shift.date,
      code: String(result.shift.code),
    };
    setFilters(query);
    setSearchVersion((version) => version + 1);
    try {
      // Import has already finished. A refresh failure must not repeat it or
      // make a successful import appear to have failed.
      const [updatedPage, updatedDetail] = await Promise.all([
        api.searchHistory(query, 0),
        api.historyDetail(result.shift),
      ]);
      setPage(updatedPage);
      setApplied(query);
      setSearched(true);
      setDetail(updatedDetail);
      setStatus(`${outcome}. Showing ${shiftName(result.shift)}.`);
      window.requestAnimationFrame(() => detailHeadingRef.current?.focus());
    } catch (err) {
      setStatus("");
      setError(`${outcome}, but History could not be refreshed: ${errorText(err)}. Search for the shift again.`);
    } finally {
      setBusy(false);
    }
  }

  async function refreshDetailAfterAction(shift: Shift, label: string) {
    try {
      const refreshed = await api.historyDetail(shift);
      setDetail((current) =>
        current && sameShift(current.shift, shift) ? refreshed : current,
      );
      setPage((current) =>
        current
          ? {
              ...current,
              rows: current.rows.map((row) =>
                sameShift(row.shift, shift)
                  ? {
                      ...row,
                      publicationCount: refreshed.publications.length,
                      publishedCount: refreshed.publications.filter(
                        (job) =>
                          job.canRetry === false || job.stage.startsWith("Published"),
                      ).length,
                    }
                  : row,
              ),
            }
          : current,
      );
    } catch (err) {
      // The report action has already committed; never retry it because a
      // follow-up history refresh failed.
      const message = `${label}, but the history view could not be refreshed: ${errorText(err)}`;
      setActionFeedback({ message, error: true });
      setError(message);
    }
  }

  async function runHistoricalAction(
    shift: Shift,
    label: string,
    operation: () => Promise<string>,
  ): Promise<boolean> {
    if (busy) return false;
    setBusy(true);
    setError("");
    setStatus(label);
    setActionFeedback({ message: label, error: false });
    try {
      const result = await operation();
      setStatus(result);
      setActionFeedback({ message: result, error: false });
      await refreshDetailAfterAction(shift, "The historical report action completed");
      return true;
    } catch (err) {
      const message = errorText(err);
      setError(message);
      setActionFeedback({ message, error: true });
      setStatus("The historical report action could not finish.");
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function exportHistorical(format: "word" | "pdf") {
    const target = exportShift;
    const directory = exportFolder.trim();
    if (!target) return;
    if (!directory) {
      setError("Choose an export folder before exporting the historical report.");
      return;
    }
    const completed = await runHistoricalAction(
      target,
      format === "word" ? "Exporting historical Word report…" : "Exporting historical PDF…",
      () =>
        format === "word"
          ? api.exportHistoryWord(target, directory)
          : api.exportHistoryPdf(target, directory),
    );
    if (completed) setExportShift(null);
  }

  async function publishHistorical() {
    const target = publishShift;
    const reports = reportsFolder.trim();
    const archive = archiveFolder.trim();
    if (!target) return;
    if (!reports || !archive) {
      setDestinationError("Choose both the synced Dropbox Reports folder and Word archive folder.");
      return;
    }
    const completed = await runHistoricalAction(
      target,
      "Publishing historical report to Dropbox…",
      () => api.publishHistory(target, reports, archive),
    );
    if (completed) setPublishShift(null);
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    setFiltersOpen(false);
    setSearchVersion((version) => version + 1);
    void search(filters, 0);
  }
  return (
    <>
      <header className="page-heading">
        <div>
          <h1>History</h1>
          <p>Search past shifts and review their records.</p>
        </div>
        <div className="history-heading-actions">
          <button className="button" onClick={() => setImportOpen(true)} disabled={busy}>
            <FileSearch size={16} aria-hidden="true" /> Find local report
          </button>
          <button className="button" onClick={() => setFiltersOpen(true)}>
            <SlidersHorizontal size={16} /> Search & filters
          </button>
        </div>
      </header>
      {filtersApplied && <div className="history-filter-summary">
        <span>Filters active</span>
        <button type="button" className="text-button" disabled={busy} onClick={() => {
          setFilters(initialFilters);
          setSearchVersion((version) => version + 1);
          setStatus("");
          void search(initialFilters, 0);
        }}>Clear filters</button>
      </div>}
      {importOpen && <LocalReportImport onClose={() => setImportOpen(false)} onImported={(result) => void showImportedShift(result)} />}
      {filtersOpen && <Modal title="Search history" onClose={() => setFiltersOpen(false)}>
      <form className="modal-form history-filters" onSubmit={submit}>
        <label className="field history-search">
          <span>Search text</span>
          <input
            value={filters.text}
            onChange={(event) => update("text", event.target.value)}
            placeholder="Activity, note, or imported report text"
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
            <PaginatedList items={page.rows} label="History" listClassName="history-list"
              offset={page.offset} hasPreviousPage={page.offset > 0} hasNextPage={page.hasMore}
              disabled={busy} resetKey={`${JSON.stringify(applied)}/${searchVersion}`}
              onPreviousPage={() => void search(applied, Math.max(0, page.offset - 6))}
              onNextPage={() => void search(applied, page.offset + 6)}
              renderItem={(row) => (<li
                  key={`${row.shift.date}/${row.shift.code}`}
                  className="history-card"
                  onContextMenu={(event) => openContextMenu(event, row.shift, event.currentTarget, isImportedOnly(row))}
                >
                  <button
                    className={`history-row ${detail && sameShift(detail.shift, row.shift) ? "selected" : ""}`}
                    onClick={() => void select(row.shift)}
                    onContextMenu={(event) => openContextMenu(event, row.shift, event.currentTarget, isImportedOnly(row))}
                    onKeyDown={(event) => openKeyboardMenu(event, row.shift, event.currentTarget, isImportedOnly(row))}
                    aria-haspopup="menu"
                    aria-expanded={menu?.shift && sameShift(menu.shift, row.shift) ? "true" : undefined}
                    disabled={busy}
                  >
                    <strong>{shiftName(row.shift)}</strong>
                    <span>
                      {row.activityCount}{" "}
                      {row.activityCount === 1 ? "activity" : "activities"} ·{" "}
                      {row.noteCount} {row.noteCount === 1 ? "note" : "notes"}
                      {row.importedCount > 0 && ` · ${row.importedCount} imported ${row.importedCount === 1 ? "report" : "reports"}`}
                    </span>
                    <small>
                      {row.publicationCount
                        ? `${row.publishedCount} published of ${row.publicationCount} jobs`
                        : "No publication jobs"}
                    </small>
                  </button>
                  <button
                    type="button"
                    className="icon-button history-actions-trigger"
                    aria-label={`Actions for ${shiftName(row.shift)}`}
                    aria-haspopup="menu"
                    aria-expanded={menu?.shift && sameShift(menu.shift, row.shift) ? "true" : undefined}
                    onClick={(event) => {
                      event.stopPropagation();
                      const bounds = event.currentTarget.getBoundingClientRect();
                      openMenuAt(row.shift, bounds.right, bounds.bottom, event.currentTarget, isImportedOnly(row));
                    }}
                    onContextMenu={(event) => {
                      event.preventDefault();
                      event.stopPropagation();
                    }}
                    disabled={busy}
                  >
                    <MoreHorizontal size={17} aria-hidden="true" />
                  </button>
                </li>)} />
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
        </section>
        <section className="history-detail">
          <button className="button small history-back" onClick={() => setDetail(null)}>
            <ArrowLeft size={15} /> Back to shifts
          </button>
          <div className="section-heading">
            <div>
              <h2 ref={detailHeadingRef} tabIndex={-1}>{detail ? shiftName(detail.shift) : "Shift details"}</h2>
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
              {detail.importedReports.length > 0 && <>
                <h3>Imported reports</h3>
                <p className="muted">Text extracted from local report files.</p>
                {detail.importedReports.map((report, index) => <details className="imported-report" key={report.id}
                  open={index === 0 && detail.activities.length === 0 && detail.notes.length === 0}>
                  <summary>{report.fileName}</summary>
                  <pre>{report.text}</pre>
                </details>)}
              </>}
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
      {menu && (
        <div
          ref={menuRef}
          className="history-context-menu"
          role="menu"
          aria-label={`Actions for ${shiftName(menu.shift)}`}
          style={{ left: menu.left, top: menu.top }}
        >
          <div className="history-context-heading">{shiftName(menu.shift)}</div>
          <button
            type="button"
            role="menuitem"
            onClick={() => { if (!menu.importedOnly) openPublish(menu.shift); }}
            disabled={busy}
            aria-disabled={menu.importedOnly || undefined}
            aria-describedby={menu.importedOnly ? "history-import-only-note" : undefined}
          >
            <Send size={16} aria-hidden="true" /> Publish to Dropbox
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => { if (!menu.importedOnly) openExport(menu.shift); }}
            disabled={busy}
            aria-disabled={menu.importedOnly || undefined}
            aria-describedby={menu.importedOnly ? "history-import-only-note" : undefined}
          >
            <FileDown size={16} aria-hidden="true" /> Export report…
          </button>
          {menu.importedOnly && <p id="history-import-only-note" className="history-import-only-note">
            Imported text cannot be used to generate a report. Export and publish require saved activities or notes.
          </p>}
        </div>
      )}
      {exportShift && (
        <Modal
          title={`Export ${shiftName(exportShift)}`}
          onClose={() => {
            if (!busy) {
              setExportShift(null);
              setActionFeedback(null);
            }
          }}
        >
          <div className="history-action-dialog">
            <p>Choose an existing folder for the historical report.</p>
            <PathField
              label="Export folder"
              value={exportFolder}
              onChange={setExportFolder}
            />
            {actionFeedback && (
              <div
                className={`operation-status ${actionFeedback.error ? "has-error" : ""}`}
                role={actionFeedback.error ? "alert" : "status"}
              >
                {actionFeedback.message}
              </div>
            )}
            <div className="modal-actions">
              <button
                type="button"
                className="button"
                disabled={busy || !exportFolder.trim()}
                onClick={() => void exportHistorical("word")}
              >
                <FileDown size={16} /> Export Word
              </button>
              <button
                type="button"
                className="button primary"
                disabled={busy || !exportFolder.trim()}
                onClick={() => void exportHistorical("pdf")}
              >
                <FileDown size={16} /> Export PDF
              </button>
            </div>
          </div>
        </Modal>
      )}
      {publishShift && (
        <Modal
          title={`Publish ${shiftName(publishShift)}`}
          onClose={() => {
            if (!busy) {
              setPublishShift(null);
              setActionFeedback(null);
            }
          }}
        >
          <div className="history-action-dialog">
            <p>Publish this historical report to the synced Dropbox folder.</p>
            {destinationMessage && <p className="destination-message">{destinationMessage}</p>}
            {destinationError && <p className="form-error" role="status">{destinationError}</p>}
            <PathField
              label="Shared Dropbox Reports folder"
              value={reportsFolder}
              onChange={(value) => {
                setReportsFolder(value);
                if (value.trim()) {
                  setDestinationError("");
                  setDestinationMessage("Using the selected Reports folder.");
                }
              }}
            />
            <PathField
              label="Word archive folder"
              value={archiveFolder}
              onChange={setArchiveFolder}
            />
            {defaultsLoading && <p className="muted-note">Loading publication folders…</p>}
            <p className="muted-note">
              The Dropbox folder receives the published PDF; the Word original is archived locally.
            </p>
            {actionFeedback && (
              <div
                className={`operation-status ${actionFeedback.error ? "has-error" : ""}`}
                role={actionFeedback.error ? "alert" : "status"}
              >
                {actionFeedback.message}
              </div>
            )}
            <div className="modal-actions">
              <button
                type="button"
                className="button"
                onClick={() => {
                  setPublishShift(null);
                  setActionFeedback(null);
                }}
                disabled={busy}
              >
                Cancel
              </button>
              <button
                type="button"
                className="button primary"
                disabled={busy || defaultsLoading || !reportsFolder.trim() || !archiveFolder.trim()}
                onClick={() => void publishHistorical()}
              >
                <Send size={16} /> Publish to Dropbox
              </button>
            </div>
          </div>
        </Modal>
      )}
      {status && !error && (
        <div className="operation-status" role="status">
          {status}
        </div>
      )}
    </>
  );
}
