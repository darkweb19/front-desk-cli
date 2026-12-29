import { ChevronDown, CircleAlert, CircleCheck, Clock3, FilePlus2, FileText, LoaderCircle, Plus, RotateCw, Send, X } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { attentionFirst, canPublish, countFiles, folderLabels, type BulkFile } from "../publication/bulkFiles";
import type { BulkPublishControl } from "../publication/useBulkPublish";
import "./bulk-publish.css";

const rowStates = {
  ready: { label: "Ready", icon: FileText },
  publishing: { label: "Publishing", icon: Clock3 },
  published: { label: "Published", icon: CircleCheck },
  failed: { label: "Needs attention", icon: CircleAlert },
};

const reportCount = (count: number) => `${count} ${count === 1 ? "report" : "reports"}`;

function BulkSummary({ files }: { files: BulkFile[] }) {
  const counts = countFiles(files);
  // A file being retried already has a job. The others belong to the batch being published.
  const batch = files.filter((file) => file.state === "publishing" && file.jobId === null).length;
  const spinner = <LoaderCircle size={17} className="preview-spinner" aria-hidden="true" />;
  if (batch) return <span>{spinner} Publishing {reportCount(batch)}…</span>;
  if (counts.ready === files.length) return <strong>{reportCount(files.length)} ready</strong>;
  return (
    <>
      {counts.ready > 0 && <span><FileText size={17} aria-hidden="true" /> {counts.ready} ready</span>}
      {counts.published > 0 && (
        <span className="published"><CircleCheck size={17} aria-hidden="true" /> {counts.published} published</span>
      )}
      {counts.failed > 0 && (
        <span className="failed">
          <CircleAlert size={17} aria-hidden="true" /> {counts.failed} {counts.failed === 1 ? "needs" : "need"} attention
        </span>
      )}
      {counts.publishing > 0 && <span>{spinner} {counts.publishing} publishing</span>}
    </>
  );
}

function BulkFileRow({ file, folder, busy, onRemove, onRetry }: {
  file: BulkFile;
  folder: string | undefined;
  busy: boolean;
  onRemove: () => void;
  onRetry: () => void;
}) {
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const { label, icon: Icon } = rowStates[file.state];
  const failed = file.state === "failed";
  const finished = failed || file.state === "published";
  // A retried file keeps its full row at the top until the retry finishes.
  const retrying = file.state === "publishing" && file.jobId !== null;
  return (
    <li className={`bulk-row ${file.state}${retrying ? " retrying" : ""}`}>
      <Icon className="bulk-row-icon" size={17} aria-hidden="true" />
      {failed && <span className="sr-only">{label}</span>}
      <span className="bulk-row-text">
        <span className="bulk-row-name" title={file.source}>{file.fileName}</span>
        {folder && <span className="bulk-row-folder">{folder}</span>}
        {failed && <span className="bulk-row-reason">{file.detail}</span>}
      </span>
      {!failed && <span className="bulk-row-state">{label}</span>}
      {failed && file.jobId !== null && (
        <button type="button" className="button" aria-label={`Retry ${file.fileName}`} onClick={onRetry} disabled={busy}>
          <RotateCw size={15} aria-hidden="true" /> Retry
        </button>
      )}
      {canPublish(file) && (
        <button type="button" className="icon-button" aria-label={`Remove ${file.fileName}`} onClick={onRemove} disabled={busy}>
          <X size={16} aria-hidden="true" />
        </button>
      )}
      {finished && (
        <>
          <button
            type="button"
            className="icon-button"
            aria-expanded={open}
            aria-controls={detailsId}
            aria-label={`Details for ${file.fileName}`}
            onClick={() => setOpen(!open)}
          >
            <ChevronDown size={16} aria-hidden="true" />
          </button>
          <div id={detailsId} className="bulk-row-details" hidden={!open}>
            <p>{file.source}</p>
            {file.jobId !== null && <p>Job #{file.jobId}</p>}
            {file.state === "published" && <p className="bulk-row-outcome">{file.detail}</p>}
          </div>
        </>
      )}
    </li>
  );
}

export function BulkPublish({ bulk, busy, destinationsReady, destinationHelp }: {
  bulk: BulkPublishControl;
  busy: boolean;
  destinationsReady: boolean;
  destinationHelp: ReactNode;
}) {
  const { files, pickerError } = bulk;
  const publishable = files.filter(canPublish).length;
  const hasPublished = files.some((file) => file.state === "published");
  const folders = folderLabels(files);
  const notices = (
    <>
      {pickerError && <p className="form-error" role="alert">{pickerError}</p>}
      {destinationHelp}
    </>
  );
  return (
    <div className="bulk-publish">
      {/* The status element stays mounted so that screen readers hear it change. */}
      <div className={files.length ? "bulk-toolbar" : "bulk-toolbar empty"}>
        <div className="bulk-summary" role="status">{files.length > 0 && <BulkSummary files={files} />}</div>
        {files.length > 0 && (
          <div className="bulk-actions">
            <button type="button" className="button" onClick={bulk.clear} disabled={busy}>
              {hasPublished ? "Clear published" : "Clear"}
            </button>
            <button type="button" className="button" onClick={bulk.chooseFiles} disabled={busy}>
              <Plus size={16} aria-hidden="true" /> Add files
            </button>
            {publishable > 0 && (
              <button type="button" className="button primary" onClick={bulk.publish} disabled={busy || !destinationsReady}>
                <Send size={16} aria-hidden="true" /> Publish {reportCount(publishable)}
              </button>
            )}
          </div>
        )}
      </div>
      {files.length > 0 ? (
        <>
          {notices}
          <ul className="bulk-list" aria-label="Word reports" tabIndex={0}>
            {attentionFirst(files).map((file) => (
              <BulkFileRow
                key={file.source}
                file={file}
                folder={folders.get(file.source)}
                busy={busy}
                onRemove={() => bulk.removeFile(file.source)}
                onRetry={() => bulk.retry(file.source)}
              />
            ))}
          </ul>
        </>
      ) : (
        <div className="bulk-empty">
          <header className="publication-heading">
            <h2>Publish Word reports in bulk</h2>
            <p>Choose dated Word files named <code>YYYYMMDDn.docx</code>, where <code>n</code> is the shift number. The original files stay in place.</p>
          </header>
          <button type="button" className="button primary" onClick={bulk.chooseFiles} disabled={busy}>
            <FilePlus2 size={18} aria-hidden="true" /> Choose Word files
          </button>
          {notices}
        </div>
      )}
    </div>
  );
}
