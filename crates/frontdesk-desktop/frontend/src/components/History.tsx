import {
  FileDown,
  FileSearch,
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
  type HistoryWeek,
  type Shift,
  type WeekReports,
} from "../api";
import { Modal } from "./Modal";
import { PaginatedList } from "./PaginatedList";
import { PathField } from "./Fields";
import { LocalReportImport } from "./LocalReportImport";
import { ShiftDetail } from "./ShiftDetail";
import { ShiftRow, type ShiftRowActions } from "./ShiftRow";
import { uiScale } from "../uiScale";
import "./history-room.css";
import { rowFromDetail, shiftKey } from "../history/shiftRecords";
import { useShiftDetail } from "../history/useShiftDetail";
import { useHistoryWeek } from "../history/useHistoryWeek";
import { newestShift } from "../history/weeks";
import { useRoom } from "../history/useRoom";
import { WeekBar } from "./WeekBar";
import { WeekShiftList } from "./WeekShiftList";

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

// The width at which History shows one pane at a time, as in styles.css.
const onePane = "(max-width: 800px)";
// Switching back to the window looks for reports again only after this long.
const focusLookupGap = 30_000;

function isFiltering(filters: HistoryFilters) {
  return Boolean(
    filters.text || filters.from || filters.through || filters.code || filters.publication !== "any",
  );
}

function isImportedOnly(row: HistoryRow) {
  return row.importedCount > 0 && row.activityCount === 0 && row.noteCount === 0;
}

export function History({ active }: { active: boolean }) {
  const [filters, setFilters] = useState<HistoryFilters>(initialFilters);
  // A search replaces the week view with results from every week.
  const [results, setResults] = useState<{ query: HistoryFilters; page: HistoryPage } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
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
  const resultsRef = useRef<HTMLElement>(null);
  const headingRef = useRef<HTMLElement>(null);
  useRoom(headingRef);
  const weeks = useHistoryWeek({ onReports: showReports, onError: setError });
  const selection = useShiftDetail({
    active,
    onLoaded: updateRow,
    onError: setError,
  });
  // Work that finishes later must see the selection and view of that moment.
  const selectionRef = useRef(selection);
  selectionRef.current = selection;
  const activeRef = useRef(active);
  activeRef.current = active;
  const searching = useRef(false);
  searching.current = results !== null;
  const update = (field: keyof HistoryFilters, value: string) =>
    setFilters((previous) => ({ ...previous, [field]: value }));

  function openMenuAt(
    shift: Shift,
    left: number,
    top: number,
    opener: HTMLElement | null,
    importedOnly: boolean,
  ) {
    // Keep a menu opened near the right or bottom edge reachable at larger sizes.
    const scale = uiScale();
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

  function openContextMenu(event: ReactMouseEvent<HTMLElement>, row: HistoryRow, opener: HTMLElement) {
    event.preventDefault();
    event.stopPropagation();
    openMenuAt(row.shift, event.clientX, event.clientY, opener, isImportedOnly(row));
  }

  function openKeyboardMenu(event: ReactKeyboardEvent<HTMLElement>, row: HistoryRow, opener: HTMLElement) {
    if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) {
      return;
    }
    event.preventDefault();
    const bounds = opener.getBoundingClientRect();
    openMenuAt(row.shift, bounds.left + 12, bounds.bottom - 4, opener, isImportedOnly(row));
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

  const rowActions: ShiftRowActions = {
    selected: selection.shift,
    menuShift: menu?.shift ?? null,
    disabled: busy,
    onSelect: selectShift,
    onContextMenu: openContextMenu,
    onMenuKey: openKeyboardMenu,
    onMenuButton: (row, opener) => {
      const bounds = opener.getBoundingClientRect();
      openMenuAt(row.shift, bounds.right, bounds.bottom, opener, isImportedOnly(row));
    },
  };

  function updateRow(detail: HistoryDetail) {
    weeks.updateRow(detail);
    setResults((current) =>
      current && {
        ...current,
        page: {
          ...current.page,
          rows: current.page.rows.map((row) =>
            sameShift(row.shift, detail.shift) ? rowFromDetail(row, detail) : row,
          ),
        },
      },
    );
  }

  /**
   * Keeps the open shift when the loaded week has it. Otherwise a two-pane
   * window opens the week's newest shift, without moving focus to it.
   */
  function settleSelection(next: HistoryWeek, refresh: boolean) {
    const open = selectionRef.current;
    const kept = open.shift;
    if (kept && next.rows.some((row) => sameShift(row.shift, kept))) {
      void open.reload();
      return;
    }
    // Selecting in a one-pane window would hide the list. A refresh there must
    // not take away the record being read.
    if (window.matchMedia(onePane).matches) {
      if (!refresh) open.clear();
      return;
    }
    const newest = newestShift(next.rows);
    if (newest && activeRef.current) void open.select(newest);
    else open.clear();
  }

  /**
   * The open week's Word reports were looked for. The pane catches up, and a
   * two-pane window that had nothing to open takes what has turned up.
   */
  function showReports({ week, changed, unreadable }: WeekReports, before: HistoryWeek) {
    const open = selectionRef.current;
    open.afterWeekLookup(changed, unreadable);
    if (open.shift || newestShift(before.rows) || !activeRef.current || searching.current) return;
    if (window.matchMedia(onePane).matches) return;
    const newest = newestShift(week.rows);
    if (newest) void open.select(newest);
  }

  async function openWeek(date: string | null, refresh = false) {
    setError("");
    try {
      const next = await weeks.load(date);
      if (next) settleSelection(next, refresh);
    } catch (err) {
      setError(errorText(err));
    }
  }

  function chooseWeek(date: string | null) {
    setStatus("");
    void openWeek(date);
  }

  // Coming back to History shows what has been recorded since.
  useEffect(() => {
    if (active && !searching.current) void openWeek(weeks.current(), true);
  }, [active]);

  // A report saved in Word shows up when the guard switches back. The shown week
  // is asked for by its own date, and what is selected stays selected.
  async function refreshWeek(date: string) {
    setError("");
    try {
      if (await weeks.load(date)) void selectionRef.current.reload();
    } catch (err) {
      setError(errorText(err));
    }
  }

  const onWindowFocus = useRef(() => {});
  onWindowFocus.current = () => {
    if (!active || results || busy || !weeks.week || weeks.loading) return;
    if (weeks.lookupAge() >= focusLookupGap) void refreshWeek(weeks.week.week.start);
  };
  useEffect(() => {
    const listener = () => onWindowFocus.current();
    window.addEventListener("focus", listener);
    return () => window.removeEventListener("focus", listener);
  }, []);

  function selectShift(shift: Shift) {
    setError("");
    void selection.select(shift);
    // A narrow window swaps the list for the record, so focus follows it.
    if (window.matchMedia(onePane).matches) {
      window.requestAnimationFrame(() => detailHeadingRef.current?.focus());
    }
  }

  function backToShifts() {
    const key = selection.shift ? shiftKey(selection.shift) : "";
    selection.clear();
    window.requestAnimationFrame(() =>
      resultsRef.current?.querySelector<HTMLElement>(`[data-shift="${key}"]`)?.focus(),
    );
  }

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
    weeks.cancel();
    try {
      const page = await api.searchHistory(query, offset);
      setResults({ query, page });
      selection.clear();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }
  function resetFilters() {
    setFilters(initialFilters);
    setSearchVersion((version) => version + 1);
    setResults(null);
  }
  /** Back to the week that was open before the search. */
  function leaveSearch() {
    resetFilters();
    setStatus("");
    void openWeek(weeks.current());
  }
  async function showImportedShift(result: { shift: Shift; imported: boolean }) {
    setImportOpen(false);
    setBusy(true);
    setError("");
    const outcome = result.imported ? "Report text imported" : "This report was already imported";
    setStatus(`${outcome}. Loading its shift…`);
    resetFilters();
    try {
      // Import has already finished. A refresh failure must not repeat it or
      // make a successful import appear to have failed.
      const [week, updatedDetail] = await Promise.all([
        weeks.load(result.shift.date),
        api.historyDetail(result.shift),
      ]);
      // Another week was asked for while this one loaded.
      if (!week) {
        setStatus(`${outcome}.`);
        return;
      }
      selection.show(updatedDetail);
      setStatus(`${outcome}. Showing ${shiftName(result.shift)}.`);
      window.requestAnimationFrame(() => {
        resultsRef.current
          ?.querySelector(`[data-shift="${shiftKey(result.shift)}"]`)
          ?.scrollIntoView({ block: "nearest" });
        detailHeadingRef.current?.focus();
      });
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
      selection.refresh(refreshed);
      updateRow(refreshed);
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
    if (!isFiltering(filters)) {
      leaveSearch();
      return;
    }
    setSearchVersion((version) => version + 1);
    void search(filters, 0);
  }
  return (
    <>
      <header ref={headingRef} className={`page-heading ${selection.shift ? "history-record-open" : ""}`}>
        <div>
          <h1>History</h1>
          <p>Search past shifts and review their records.</p>
        </div>
        <div className="history-heading-actions">
          <button className="button" title="Find local report" onClick={() => setImportOpen(true)} disabled={busy}>
            <FileSearch size={16} aria-hidden="true" /> Find local report
          </button>
          <button className="button" title="Search & filters" onClick={() => setFiltersOpen(true)}>
            <SlidersHorizontal size={16} aria-hidden="true" /> Search & filters
          </button>
        </div>
      </header>
      {!results && weeks.week && (
        <WeekBar week={weeks.week} active={active} recordOpen={Boolean(selection.shift)} onOpen={chooseWeek} />
      )}
      {results && <div className="history-filter-summary">
        <span>Search results from all weeks</span>
        <button type="button" className="text-button" disabled={busy} onClick={leaveSearch}>Clear search</button>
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
      <div className={`history-layout ${results ? "" : "week-view"} ${selection.shift ? "has-detail" : ""}`}>
        {results ? (
          <section className="history-results" ref={resultsRef}>
            <div className="section-heading">
              <div>
                <h2>Shifts</h2>
                <p>Select a shift to view details.</p>
              </div>
            </div>
            {results.page.rows.length ? (
              <PaginatedList items={results.page.rows} label="History" listClassName="history-list"
                offset={results.page.offset} hasPreviousPage={results.page.offset > 0} hasNextPage={results.page.hasMore}
                disabled={busy} resetKey={`${JSON.stringify(results.query)}/${searchVersion}`}
                onPreviousPage={() => void search(results.query, Math.max(0, results.page.offset - 6))}
                onNextPage={() => void search(results.query, results.page.offset + 6)}
                renderItem={(row) => (
                  <ShiftRow key={shiftKey(row.shift)} row={row} name={shiftName(row.shift)} showSource actions={rowActions} />
                )} />
            ) : (
              <div className="empty-state compact">
                <h3>{busy ? "Searching…" : "No shifts found"}</h3>
                <p>Try a different search or date range.</p>
              </div>
            )}
          </section>
        ) : (
          <WeekShiftList week={weeks.week} loading={weeks.loading} looking={weeks.looking}
            unreadable={weeks.unreadable} concealed={!active || Boolean(selection.shift)}
            sectionRef={resultsRef} actions={rowActions} onThisWeek={() => chooseWeek(null)}
            onRetry={() => chooseWeek(weeks.current())} />
        )}
        <ShiftDetail
          shift={selection.shift}
          today={weeks.week?.today}
          detail={selection.detail}
          lookup={selection.lookup}
          headingRef={detailHeadingRef}
          onBack={backToShifts}
          onLookAgain={() => {
            // The button goes away while the search runs.
            detailHeadingRef.current?.focus();
            selection.lookAgain();
          }}
          onFindManually={() => setImportOpen(true)}
        />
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
