import { open } from "@tauri-apps/plugin-dialog";
import { FileDown, FilePlus2, FileText, RefreshCw, RotateCw, Send, UsersRound, X } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import {
  api,
  errorText,
  sameShift,
  shiftName,
  type PublicationJob,
  type ReportPreview,
  type Shift,
  type ShiftGuards,
} from "../api";
import { PathField } from "./Fields";
import { GuardDetailsDialog } from "./GuardDetails";
import { PaginatedList } from "./PaginatedList";
import { PublicationResults, type BatchResult } from "./PublicationResults";
import { PreviewEmpty, PreviewLoading, ReportPreviewPane } from "./ReportPreviewPane";
import "./report-workspace.css";
import "./publication.css";

const reportTabs = [
  { id: "preview", label: "Preview" },
  { id: "export", label: "Export" },
  { id: "publish", label: "Publish" },
  { id: "jobs", label: "Jobs" },
] as const;
type ReportTab = (typeof reportTabs)[number]["id"];
const publishTabs = [
  { id: "folders", label: "Destinations" },
  { id: "generate", label: "Current report" },
  { id: "existing", label: "Bulk Word" },
] as const;
type PublishTab = (typeof publishTabs)[number]["id"];
type PreviewRequest = "reopen" | "retry" | "refresh";
function fileName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

function navigateTabs<T extends string>(
  event: KeyboardEvent<HTMLButtonElement>,
  tabs: readonly { id: T }[],
  index: number,
  select: (id: T) => void,
) {
  const last = tabs.length - 1;
  const next = event.key === "Home" ? 0
    : event.key === "End" ? last
    : event.key === "ArrowRight" ? (index + 1) % tabs.length
    : event.key === "ArrowLeft" ? (index + last) % tabs.length
    : undefined;
  if (next === undefined) return;
  event.preventDefault();
  select(tabs[next].id);
  event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>("[role=tab]")[next]?.focus();
}

export function Reports({
  shift,
  active = true,
  revision = 0,
}: {
  shift: Shift;
  active?: boolean;
  revision?: number;
}) {
  const [tab, setTab] = useState<ReportTab>("preview");
  const [publishStep, setPublishStep] = useState<PublishTab>("folders");
  const [loadedPreview, setLoadedPreview] = useState<{ report: ReportPreview; revision: number } | null>(null);
  const preview = loadedPreview?.revision === revision && sameShift(loadedPreview.report.shift, shift)
    ? loadedPreview.report
    : null;
  const [jobs, setJobs] = useState<PublicationJob[]>([]);
  const [jobsLoading, setJobsLoading] = useState(false);
  const [jobsError, setJobsError] = useState("");
  const [jobFilter, setJobFilter] = useState("all");
  const [exportFolder, setExportFolder] = useState("");
  const [guardDetails, setGuardDetails] = useState<ShiftGuards | null>(null);
  const [guardLoading, setGuardLoading] = useState(true);
  const [guardError, setGuardError] = useState("");
  const [guardOpen, setGuardOpen] = useState(false);
  const [reportsFolder, setReportsFolder] = useState("");
  const [archiveFolder, setArchiveFolder] = useState("");
  const [destinationMessage, setDestinationMessage] = useState("");
  const [destinationError, setDestinationError] = useState("");
  const [defaultsLoading, setDefaultsLoading] = useState(true);
  const [selectedSources, setSelectedSources] = useState<string[]>([]);
  const [batchResults, setBatchResults] = useState<BatchResult[]>([]);
  const [pickerError, setPickerError] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const refreshVersion = useRef(0);
  const jobsVersion = useRef(0);
  const pendingRefresh = useRef<{ shift: Shift; revision: number } | null>(null);
  const reportQueue = useRef<Promise<void>>(Promise.resolve());
  const pendingWork = useRef(0);
  const guardLoadVersion = useRef(0);
  const exportFolderEdited = useRef(false);
  const currentShift = useRef(shift);
  currentShift.current = shift;

  async function loadGuardDetails(target: Shift) {
    const request = ++guardLoadVersion.current;
    setGuardLoading(true);
    setGuardError("");
    try {
      const result = await api.shiftGuards(target);
      if (request !== guardLoadVersion.current || !sameShift(currentShift.current, target)) return;
      setGuardDetails(result);
      if (!exportFolderEdited.current) setExportFolder(result.wordFolder);
    } catch (err) {
      if (request === guardLoadVersion.current && sameShift(currentShift.current, target)) {
        setGuardError(errorText(err));
      }
    } finally {
      if (request === guardLoadVersion.current) setGuardLoading(false);
    }
  }

  useEffect(() => {
    exportFolderEdited.current = false;
    setExportFolder("");
    setGuardDetails(null);
    setGuardOpen(false);
    void loadGuardDetails(shift);
    return () => { guardLoadVersion.current += 1; };
  }, [shift.date, shift.code]);

  function guardDetailsSaved(target: Shift, saved: ShiftGuards) {
    if (!sameShift(currentShift.current, target)) return;
    guardLoadVersion.current += 1;
    setGuardLoading(false);
    setGuardError("");
    setGuardDetails(saved);
    if (!exportFolderEdited.current) setExportFolder(saved.wordFolder);
    // The save is committed. Refresh separately so a preview failure never
    // appears to be a failed save or leaves the older snapshot exportable.
    setLoadedPreview(null);
    void refresh(target, "refresh");
  }

  function beginWork() {
    pendingWork.current += 1;
    setBusy(true);
  }

  function endWork() {
    pendingWork.current = Math.max(0, pendingWork.current - 1);
    setBusy(pendingWork.current > 0);
  }

  function enqueueReportOperation<T>(operation: () => Promise<T>): Promise<T> {
    const queued = reportQueue.current.then(operation, operation);
    reportQueue.current = queued.then(
      () => undefined,
      () => undefined,
    );
    return queued;
  }

  async function refreshJobs(target: Shift) {
    const request = ++jobsVersion.current;
    setJobsLoading(true);
    setJobsError("");
    try {
      const result = await api.jobs(target);
      if (request === jobsVersion.current) setJobs(result);
    } catch (err) {
      if (request === jobsVersion.current) setJobsError(errorText(err));
    } finally {
      if (request === jobsVersion.current) setJobsLoading(false);
    }
  }

  async function refresh(target: Shift, mode: PreviewRequest): Promise<boolean> {
    const request = ++refreshVersion.current;
    pendingRefresh.current = { shift: target, revision };
    beginWork();
    setError("");
    if (mode !== "reopen" || !preview) {
      setStatus("Preparing report preview…");
      setLoadedPreview(null);
    }
    let loaded = false;
    try {
      await enqueueReportOperation(async () => {
        // Skip a queued refresh if a newer shift, mutation or page entry superseded it.
        if (request !== refreshVersion.current) return;
        try {
          const report = await api.refreshReport(target, mode === "refresh");
          if (request !== refreshVersion.current) return;
          setLoadedPreview((previous) => ({
            report: previous?.report.previewId === report.previewId
              ? previous.report
              : report,
            revision,
          }));
          setStatus("");
          loaded = true;
        } catch (err) {
          if (request === refreshVersion.current) {
            setLoadedPreview(null);
            setError(errorText(err));
            setStatus("Could not load the report.");
          }
        }
      });
    } finally {
      if (request === refreshVersion.current) pendingRefresh.current = null;
      endWork();
    }
    return loaded;
  }

  useEffect(() => {
    if (active) setTab("preview");
  }, [active]);

  useEffect(() => {
    if (active && tab === "jobs") void refreshJobs(shift);
  }, [active, tab, shift.date, shift.code]);

  useEffect(() => {
    const pending = pendingRefresh.current;
    if (active && !(pending?.revision === revision && sameShift(pending.shift, shift))) {
      void refresh(shift, "reopen");
    }
  }, [active, shift.date, shift.code, revision]);

  useEffect(() => {
    let cancelled = false;
    setDefaultsLoading(true);
    setDestinationError("");
    void api
      .publicationDefaults()
      .then((defaults) => {
        if (cancelled) return;
        setReportsFolder(defaults.reportsFolder ?? "");
        setArchiveFolder(defaults.archiveFolder);
        if (defaults.reportsFolder) {
          setDestinationMessage("Shared Dropbox destination found automatically.");
        } else {
          setDestinationMessage(
            "No shared Dropbox destination was found. Choose the Reports folder below.",
          );
          setDestinationError(defaults.discoveryError ?? "Choose a Reports folder to continue.");
        }
      })
      .catch((err) => {
        if (cancelled) return;
        setDestinationMessage("Choose the shared Reports folder to continue.");
        setDestinationError(errorText(err));
      })
      .finally(() => {
        if (!cancelled) setDefaultsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  async function run(
    label: string,
    operation: (target: Shift) => Promise<string>,
  ) {
    // A disabled button can still receive an event before React commits the
    // latest busy state. Do not let such a click queue behind a newer refresh.
    if (pendingWork.current > 0) return;
    // Report generation always uses the shift captured by its visible preview.
    const target = preview?.shift ?? currentShift.current;
    beginWork();
    setError("");
    setStatus(label);
    try {
      const result = await enqueueReportOperation(() => operation(target));
      setStatus(result);
      if (tab === "publish" || tab === "jobs") void refreshJobs(target);
    } catch (err) {
      const message = errorText(err);
      if (message.startsWith("The saved report details have changed since this preview.")) {
        setTab("preview");
        setError("");
        setStatus("Refreshing the report preview…");
        const refreshed = await refresh(currentShift.current, "retry");
        if (refreshed) {
          setError("");
          setStatus("The preview was refreshed. Review it, then retry the report action.");
        }
      } else {
        setError(message);
        setStatus("Report operation could not finish.");
        if (tab === "publish" || tab === "jobs") void refreshJobs(target);
      }
    } finally {
      endWork();
    }
  }

  async function chooseSources() {
    setPickerError("");
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: "Dated Word reports", extensions: ["docx"] }],
      });
      const chosen = typeof paths === "string" ? [paths] : paths ?? [];
      if (chosen.length) {
        setSelectedSources((current) => [...new Set([...current, ...chosen])]);
      }
    } catch (err) {
      setPickerError(`Could not open the file picker: ${errorText(err)}`);
    }
  }

  function removeSource(path: string) {
    setSelectedSources((current) => current.filter((item) => item !== path));
  }

  async function publishSelected() {
    if (pendingWork.current || !selectedSources.length || !destinationsReady) return;
    const sources = [...selectedSources];
    const reports = reportsFolder.trim();
    const archive = archiveFolder.trim();
    beginWork();
    setError("");
    setStatus(`Publishing ${sources.length} Word report${sources.length === 1 ? "" : "s"}…`);
    setBatchResults(
      sources.map((source) => ({
        source,
        fileName: fileName(source),
        jobId: null,
        success: false,
        detail: "Waiting for the publication result…",
        state: "pending",
      })),
    );
    try {
      const results = await api.publishWordBatch(sources, reports, archive);
      setBatchResults(
        results.map((result) => ({
          ...result,
          state: result.success ? "published" : "failed",
        })),
      );
      const published = results.filter((result) => result.success).length;
      const submitted = new Set(results.filter((result) => result.success || result.jobId !== null).map((result) => result.source));
      setSelectedSources((current) => current.filter((source) => !submitted.has(source)));
      setStatus(
        `Finished publishing: ${published} of ${results.length} report${results.length === 1 ? "" : "s"} completed.`,
      );
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      setBatchResults(
        sources.map((source) => ({
          source,
          fileName: fileName(source),
          jobId: null,
          success: false,
          detail: message,
          state: "failed",
        })),
      );
      setError(message);
      setStatus("Could not publish the selected reports.");
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  function updateBatchResult(index: number, update: Partial<BatchResult>) {
    setBatchResults((current) =>
      current.map((result, resultIndex) =>
        resultIndex === index ? { ...result, ...update } : result,
      ),
    );
  }

  async function retryBatchResult(index: number) {
    const result = batchResults[index];
    if (pendingWork.current || result?.jobId == null) return;
    beginWork();
    updateBatchResult(index, { state: "pending", detail: "Retrying publication…" });
    try {
      const detail = await api.retryJob(currentShift.current, result.jobId);
      updateBatchResult(index, { state: "published", success: true, detail });
      setStatus(`${result.fileName} was published successfully.`);
      setError("");
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      updateBatchResult(index, { state: "failed", success: false, detail: message });
      setError(message);
      setStatus(`Retry failed for ${result.fileName}.`);
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  const snapshotReady = Boolean(
    preview && sameShift(preview.shift, shift) && preview.canGenerate,
  );
  const destinationsReady = Boolean(reportsFolder.trim() && archiveFolder.trim());
  function showDestinations() {
    setPublishStep("folders");
    document.getElementById("publish-tab-folders")?.focus();
  }

  const destinationHelp = !destinationsReady && (
    <div className="publication-notice">
      <p>Choose the shared Reports folder and a Word archive folder before publishing.</p>
      <button type="button" className="button" onClick={showDestinations}>Set destinations</button>
    </div>
  );
  const filteredJobs = jobs.filter(
    (job) =>
      jobFilter === "all" ||
      (jobFilter === "complete" ? !job.canRetry : job.canRetry),
  );

  return (
    <>
      <header className="page-heading">
        <div>
          <h1>Reports</h1>
          <p>Review the saved shift, then export or publish its report.</p>
        </div>
        <div className="report-heading-actions">
          <button type="button" className="button" aria-label="Guard details" aria-haspopup="dialog" title="Guard details" onClick={(event) => {
            event.currentTarget.focus();
            setGuardOpen(true);
          }}>
            <UsersRound size={16} aria-hidden="true" /> <span>Guard details</span>
          </button>
          <button type="button" className="button" aria-label="Refresh preview" title="Refresh preview" onClick={() => void refresh(shift, "refresh")} disabled={busy}>
            <RefreshCw size={16} aria-hidden="true" /> <span>Refresh preview</span>
          </button>
        </div>
      </header>
      <div className="report-context">
        <span>Report for</span>
        <strong>{shiftName(preview?.shift ?? shift)}</strong>
        {guardDetails && <span className="guard-context" title={guardDetails.details.onDuty}>· On duty: <strong>{guardDetails.details.onDuty}</strong></span>}
      </div>
      <div className="tabs" role="tablist" aria-label="Report sections">
        {reportTabs.map(({ id, label }, index) => (
          <button
            key={id}
            id={`report-tab-${id}`}
            type="button"
            role="tab"
            aria-selected={tab === id}
            aria-controls="report-tab-panel"
            tabIndex={tab === id ? 0 : -1}
            onClick={() => setTab(id)}
            onKeyDown={(event) => navigateTabs(event, reportTabs, index, setTab)}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="report-body" id="report-tab-panel" role="tabpanel" aria-labelledby={`report-tab-${tab}`}>
        <div className="report-preview-panel" hidden={tab !== "preview"}>
          {preview
            ? <ReportPreviewPane key={preview.previewId} preview={preview} onExport={() => {
              setTab("export");
              document.getElementById("report-tab-export")?.focus();
            }} />
            : busy
              ? <PreviewLoading />
              : <PreviewEmpty onRefresh={() => void refresh(shift, "refresh")} />}
        </div>
        {tab === "export" && (
          <section className="report-actions">
            <h2>Export report</h2>
            <p>Choose an existing folder for the generated file.</p>
            <PathField label="Export folder" value={exportFolder} onChange={(value) => {
              exportFolderEdited.current = true;
              setExportFolder(value);
            }} description={guardDetails?.wordFolder
              ? exportFolderEdited.current
                ? "Changes here apply only to this export; your saved personal Word folder stays unchanged."
                : "Prefilled from this shift’s personal Word folder. You can change it for this export; it also applies to PDF export."
              : undefined} />
            {preview?.pdfError && <p className="muted-note">{preview.pdfError}</p>}
            <div className="button-stack">
              <button className="button" disabled={busy || !snapshotReady || !exportFolder.trim()}
                onClick={() => void run("Exporting Word report…", (target) => api.exportWord(target, exportFolder))}>
                <FileDown size={16} /> Export Word
              </button>
              <button className="button" disabled={busy || !snapshotReady || !preview?.pdfAvailable || !exportFolder.trim()}
                onClick={() => void run("Exporting PDF…", (target) => api.exportPdf(target, exportFolder))}>
                <FileDown size={16} /> Export PDF
              </button>
            </div>
            {preview && !preview.canGenerate && <p className="form-error">Correct the report before exporting.</p>}
          </section>
        )}
        {tab === "publish" && (
          <section className="publish-form">
            <div className="publish-steps" role="tablist" aria-label="Publish sections">
              {publishTabs.map(({ id, label }, index) => (
                <button
                  key={id}
                  id={`publish-tab-${id}`}
                  type="button"
                  role="tab"
                  aria-selected={publishStep === id}
                  aria-controls="publish-tab-panel"
                  tabIndex={publishStep === id ? 0 : -1}
                  onClick={() => setPublishStep(id)}
                  onKeyDown={(event) => navigateTabs(event, publishTabs, index, setPublishStep)}
                >
                  {label}
                </button>
              ))}
            </div>
            <div key={publishStep} className="publication-panel" id="publish-tab-panel" role="tabpanel" aria-labelledby={`publish-tab-${publishStep}`}>
              {publishStep === "folders" ? (
                <div className="publish-fields publication-card">
                  <header className="publication-heading">
                    <h2>Publication destinations</h2>
                    <p>Choose where PDFs are shared and where Word copies are archived.</p>
                  </header>
                  <PathField
                    label="Shared Reports folder"
                    description="Published PDFs are filed by year and month in this folder."
                    value={reportsFolder}
                    disabled={busy || defaultsLoading}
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
                    description="A copy of each Word report is kept here. The default is a local folder."
                    value={archiveFolder}
                    onChange={setArchiveFolder}
                    disabled={busy || defaultsLoading}
                  />
                  <div className="publication-destination-status" role="status">
                    {defaultsLoading ? "Looking for publication folders…" : destinationMessage}
                    {destinationError && <p className="form-error">{destinationError}</p>}
                  </div>
                </div>
              ) : publishStep === "generate" ? (
                <div className="publish-fields publication-card">
                  <div className="publish-action">
                    <header className="publication-heading">
                      <h2>Publish the current report</h2>
                      <p>Share the PDF for {shiftName(preview?.shift ?? shift)} and archive its Word copy.</p>
                    </header>
                    <button className="button primary" disabled={busy || !snapshotReady || !destinationsReady}
                      onClick={() => void run("Generating and publishing…", (target) => api.generateAndPublish(target, reportsFolder, archiveFolder))}>
                      <Send size={16} /> Generate &amp; publish
                    </button>
                  </div>
                  {destinationHelp}
                  {!snapshotReady && !busy && (
                    <div className="publication-notice">
                      <p>Review the report preview before publishing.</p>
                      <button type="button" className="button" onClick={() => {
                        setTab("preview");
                        document.getElementById("report-tab-preview")?.focus();
                      }}>Open preview</button>
                    </div>
                  )}
                </div>
              ) : (
                <div className="publish-fields bulk-publish">
                  <div className="publication-card bulk-source-card">
                    <div className="bulk-pick-row">
                      <header className="publication-heading">
                        <h2>Publish Word reports in bulk</h2>
                        <p>Choose dated Word files named <code>YYYYMMDDn.docx</code>, where <code>n</code> is the shift number. The original files stay in place.</p>
                      </header>
                      <button type="button" className="button" onClick={() => void chooseSources()} disabled={busy}>
                        <FilePlus2 size={18} aria-hidden="true" />
                        {selectedSources.length ? "Add files" : "Choose Word files"}
                      </button>
                    </div>
                    {pickerError && <p className="form-error" role="alert">{pickerError}</p>}
                    {selectedSources.length > 0 && (
                      <>
                        <div className="bulk-selection-heading">
                          <h3>{selectedSources.length} selected</h3>
                          <button type="button" className="text-button" onClick={() => setSelectedSources([])} disabled={busy}>Clear selection</button>
                        </div>
                        <ul className="selected-reports" aria-label="Selected Word reports" tabIndex={0}>
                          {selectedSources.map((source) => (
                            <li key={source}>
                              <FileText size={18} aria-hidden="true" />
                              <span title={source}>{fileName(source)}</span>
                              <button type="button" className="icon-button" aria-label={`Remove ${fileName(source)}`} onClick={() => removeSource(source)} disabled={busy}>
                                <X size={17} aria-hidden="true" />
                              </button>
                            </li>
                          ))}
                        </ul>
                      </>
                    )}
                    <div className="bulk-submit-row">
                      <button type="button" className="button primary" onClick={() => void publishSelected()} disabled={busy || !selectedSources.length || !destinationsReady}>
                        <Send size={18} aria-hidden="true" />
                        {selectedSources.length ? `Publish ${selectedSources.length} ${selectedSources.length === 1 ? "report" : "reports"}` : "Publish selected"}
                      </button>
                    </div>
                    {destinationHelp}
                  </div>
                  {batchResults.length > 0 && (
                    <PublicationResults results={batchResults} busy={busy} onRetry={(index) => void retryBatchResult(index)} />
                  )}
                </div>
              )}
            </div>
          </section>
        )}
        {tab === "jobs" && (
          <section className="jobs-pane">
            <div className="section-heading">
              <div><h2>Publication jobs</h2><p>Review the progress of published reports.</p></div>
              <label className="filter-inline">
                <span className="sr-only">Filter publication jobs</span>
                <select value={jobFilter} onChange={(event) => setJobFilter(event.target.value)}>
                  <option value="all">All jobs</option><option value="pending">Needs attention</option><option value="complete">Complete</option>
                </select>
              </label>
            </div>
            {jobsError && (
              <div className="publication-notice publication-jobs-error" role="alert">
                <p>Could not load publication jobs. {jobsError}</p>
                <button className="button" onClick={() => void refreshJobs(shift)}>Reload jobs</button>
              </div>
            )}
            {filteredJobs.length ? (
              <PaginatedList items={filteredJobs} label="Publication job" listClassName="jobs-list"
                renderItem={(job) => (<li key={job.id} className="publication-job-row">
                    <div className="publication-job-content">
                      <strong>{job.fileName}</strong>
                      <p><span className="job-stage">{job.stage}</span> <span>Job #{job.id}</span></p>
                    </div>
                    {job.canRetry && <button className="button" aria-label={`Retry ${job.fileName}`} disabled={busy}
                      onClick={() => void run("Retrying publication…", (target) => api.retryJob(target, job.id))}>
                      <RotateCw size={16} aria-hidden="true" /> Retry
                    </button>}
                  </li>)} />
            ) : jobsLoading ? <p role="status">Loading publication jobs…</p>
              : !jobsError && <div className="empty-state compact">
                <h3>{jobFilter === "all" ? "No publication jobs" : "No matching jobs"}</h3>
                <p>{jobFilter === "all" ? "Jobs appear here after you submit a report." : "Change the filter to see other jobs."}</p>
              </div>}
          </section>
        )}
      </div>
      {(status || error) && (
        <div
          className={`operation-status ${error ? "has-error" : ""}`}
          role={error ? "alert" : "status"}
        >
          {error || status}
        </div>
      )}
      {guardOpen && (
        <GuardDetailsDialog
          key={`${shift.date}/${shift.code}`}
          shift={shift}
          assignment={guardDetails}
          loading={guardLoading}
          loadError={guardError}
          onReload={() => void loadGuardDetails(shift)}
          onSaved={guardDetailsSaved}
          onPresetDeleted={(id) => setGuardDetails((current) => current?.presetId === id ? { ...current, presetId: null } : current)}
          onClose={() => setGuardOpen(false)}
        />
      )}
    </>
  );
}
