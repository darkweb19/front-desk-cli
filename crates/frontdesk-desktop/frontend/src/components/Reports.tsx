import { FileDown, RefreshCw, RotateCw, Send } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  api,
  errorText,
  sameShift,
  shiftName,
  type PublicationJob,
  type ReportPreview,
  type Shift,
} from "../api";
import { PathField } from "./Fields";

type ReportTab = "preview" | "publish" | "jobs";

export function Reports({ shift }: { shift: Shift }) {
  const [tab, setTab] = useState<ReportTab>("preview");
  const [preview, setPreview] = useState<ReportPreview | null>(null);
  const [jobs, setJobs] = useState<PublicationJob[]>([]);
  const [jobFilter, setJobFilter] = useState("all");
  const [exportFolder, setExportFolder] = useState("");
  const [reportsFolder, setReportsFolder] = useState("");
  const [archiveFolder, setArchiveFolder] = useState("");
  const [source, setSource] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const requestedShift = useRef("");
  const currentShift = useRef(shift);
  currentShift.current = shift;

  async function refresh(target: Shift) {
    setBusy(true);
    setError("");
    setStatus("Loading report…");
    setPreview(null);
    try {
      const [report, publicationJobs] = await Promise.allSettled([
        api.refreshReport(target),
        api.jobs(target),
      ]);
      if (report.status === "rejected") throw report.reason;
      setPreview(report.value);
      setStatus("Report preview ready.");
      if (publicationJobs.status === "fulfilled")
        setJobs(publicationJobs.value);
      else
        setError(
          `Report loaded, but jobs could not be refreshed: ${errorText(publicationJobs.reason)}`,
        );
    } catch (err) {
      setError(errorText(err));
      setStatus("Could not load the report.");
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    const key = `${shift.date}/${shift.code}`;
    if (!busy && requestedShift.current !== key) {
      requestedShift.current = key;
      void refresh(shift);
    }
  }, [shift.date, shift.code, busy]);

  async function run(
    label: string,
    operation: (target: Shift) => Promise<string>,
  ) {
    // Use the snapshot's shift, even if the selected shift changes during work.
    const target = preview?.shift ?? currentShift.current;
    setBusy(true);
    setError("");
    setStatus(label);
    try {
      const result = await operation(target);
      setStatus(result);
      try {
        setJobs(await api.jobs(target));
      } catch (err) {
        setError(
          `Operation completed, but jobs could not be refreshed: ${errorText(err)}`,
        );
      }
    } catch (err) {
      setError(errorText(err));
      setStatus("Report operation could not finish.");
      try {
        setJobs(await api.jobs(target));
      } catch {
        /* Preserve the operation error. */
      }
    } finally {
      setBusy(false);
    }
  }
  const snapshotReady = Boolean(
    preview && sameShift(preview.shift, shift) && preview.canGenerate,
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
          <p>Review, export and publish shift reports.</p>
        </div>
        <button
          className="button"
          onClick={() => {
            requestedShift.current = `${shift.date}/${shift.code}`;
            void refresh(shift);
          }}
          disabled={busy}
        >
          <RefreshCw size={16} /> Refresh
        </button>
      </header>
      <div className="report-context">
        <span>Report for</span>
        <strong>{shiftName(preview?.shift ?? shift)}</strong>
        <span>Refresh to include recent changes.</span>
      </div>
      <div className="tabs" role="tablist" aria-label="Report sections">
        {(["preview", "publish", "jobs"] as ReportTab[]).map((item) => (
          <button
            key={item}
            role="tab"
            aria-selected={tab === item}
            onClick={() => setTab(item)}
          >
            {item === "preview"
              ? "Preview & export"
              : item === "publish"
                ? "Publish"
                : "Jobs"}
          </button>
        ))}
      </div>
      <div className="report-body">
        {tab === "preview" && (
          <div className="report-layout">
            <section>
              <div className="subheading">
                <div>
                  <h2>Report preview</h2>
                  <p>Based on saved activities and handover notes.</p>
                </div>
              </div>
              <pre className="preview-text">
                {preview?.text ||
                  (busy ? "Loading preview…" : "Refresh to load a preview.")}
              </pre>
            </section>
            <section className="report-actions">
              <h2>Export report</h2>
              <p>Choose an existing folder for the generated file.</p>
              <PathField
                label="Export folder"
                value={exportFolder}
                onChange={setExportFolder}
              />
              <div className="button-stack">
                <button
                  className="button"
                  disabled={busy || !snapshotReady || !exportFolder.trim()}
                  onClick={() =>
                    void run("Exporting Word report…", (target) =>
                      api.exportWord(target, exportFolder),
                    )
                  }
                >
                  <FileDown size={16} /> Export Word
                </button>
                <button
                  className="button"
                  disabled={busy || !snapshotReady || !exportFolder.trim()}
                  onClick={() =>
                    void run("Exporting PDF…", (target) =>
                      api.exportPdf(target, exportFolder),
                    )
                  }
                >
                  <FileDown size={16} /> Export PDF
                </button>
              </div>
              {preview && !preview.canGenerate && (
                <p className="form-error">
                  Correct the report before exporting.
                </p>
              )}
            </section>
          </div>
        )}
        {tab === "publish" && (
          <section className="publish-form">
            <div className="subheading">
              <div>
                <h2>Publish a report</h2>
                <p>
                  Choose where to publish the PDF and archive the Word report.
                </p>
              </div>
            </div>
            <PathField
              label="Reports folder"
              value={reportsFolder}
              onChange={setReportsFolder}
            />
            <PathField
              label="Archive folder"
              value={archiveFolder}
              onChange={setArchiveFolder}
            />
            <div className="publish-action">
              <div>
                <strong>Generate & publish</strong>
                <p>
                  Generate a report from the current preview and publish it.
                </p>
              </div>
              <button
                className="button primary"
                disabled={
                  busy ||
                  !snapshotReady ||
                  !reportsFolder.trim() ||
                  !archiveFolder.trim()
                }
                onClick={() =>
                  void run("Generating and publishing…", (target) =>
                    api.generateAndPublish(
                      target,
                      reportsFolder,
                      archiveFolder,
                    ),
                  )
                }
              >
                <Send size={16} /> Generate & publish
              </button>
            </div>
            <div className="publish-divider" />
            <PathField
              label="Existing Word report"
              value={source}
              onChange={setSource}
              directory={false}
            />
            <div className="publish-action">
              <div>
                <strong>Publish Word</strong>
                <p>Publish an existing report and retain the original file.</p>
              </div>
              <button
                className="button"
                disabled={
                  busy ||
                  !source.trim() ||
                  !reportsFolder.trim() ||
                  !archiveFolder.trim()
                }
                onClick={() =>
                  void run("Publishing Word report…", (target) =>
                    api.publishWord(
                      target,
                      source,
                      reportsFolder,
                      archiveFolder,
                    ),
                  )
                }
              >
                Publish Word
              </button>
            </div>
          </section>
        )}
        {tab === "jobs" && (
          <section>
            <div className="section-heading">
              <div>
                <h2>Publication jobs</h2>
                <p>Review the progress of published reports.</p>
              </div>
              <label className="filter-inline">
                <span className="sr-only">Filter publication jobs</span>
                <select
                  value={jobFilter}
                  onChange={(event) => setJobFilter(event.target.value)}
                >
                  <option value="all">All jobs</option>
                  <option value="pending">Needs attention</option>
                  <option value="complete">Complete</option>
                </select>
              </label>
            </div>
            {filteredJobs.length ? (
              <ul className="jobs-list">
                {filteredJobs.map((job) => (
                  <li key={job.id}>
                    <div>
                      <strong>{job.fileName}</strong>
                      <p>
                        Job #{job.id}{" "}
                        <span className="job-stage">{job.stage}</span>
                      </p>
                    </div>
                    {job.canRetry && (
                      <button
                        className="button small"
                        disabled={busy}
                        onClick={() =>
                          void run("Retrying publication…", (target) =>
                            api.retryJob(target, job.id),
                          )
                        }
                      >
                        <RotateCw size={15} /> Retry
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            ) : (
              <div className="empty-state compact">
                <h3>No publication jobs</h3>
                <p>Jobs appear here when a report is published.</p>
              </div>
            )}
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
    </>
  );
}
