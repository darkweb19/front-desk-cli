import { CircleAlert, CircleCheck, Clock3, FilePlus2, FileText, LoaderCircle, RotateCw, Send, X } from "lucide-react";
import type { ReactNode } from "react";
import { canPublish, countFiles, type BulkFile } from "../publication/bulkFiles";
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

function BulkFileRow({ file, busy, onRemove, onRetry }: {
  file: BulkFile;
  busy: boolean;
  onRemove: () => void;
  onRetry: () => void;
}) {
  const { label, icon: Icon } = rowStates[file.state];
  const failed = file.state === "failed";
  return (
    <li className={`bulk-row ${file.state}`}>
      <Icon className="bulk-row-icon" size={17} aria-hidden="true" />
      {failed && <span className="sr-only">{label}</span>}
      <span className="bulk-row-text">
        <span className="bulk-row-name" title={file.source}>{file.fileName}</span>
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
  return (
    <div className="publish-fields bulk-publish">
      <div className="publication-card bulk-source-card">
        <div className="bulk-pick-row">
          <header className="publication-heading">
            <h2>Publish Word reports in bulk</h2>
            <p>Choose dated Word files named <code>YYYYMMDDn.docx</code>, where <code>n</code> is the shift number. The original files stay in place.</p>
          </header>
          <button type="button" className="button" onClick={bulk.chooseFiles} disabled={busy}>
            <FilePlus2 size={18} aria-hidden="true" />
            {files.length ? "Add files" : "Choose Word files"}
          </button>
        </div>
        {pickerError && <p className="form-error" role="alert">{pickerError}</p>}
        {files.length > 0 && (
          <>
            <div className="bulk-selection-heading">
              <div className="bulk-summary" role="status"><BulkSummary files={files} /></div>
              <button type="button" className="text-button" onClick={bulk.clear} disabled={busy}>Clear</button>
            </div>
            <ul className="bulk-list" aria-label="Word reports" tabIndex={0}>
              {files.map((file) => (
                <BulkFileRow
                  key={file.source}
                  file={file}
                  busy={busy}
                  onRemove={() => bulk.removeFile(file.source)}
                  onRetry={() => bulk.retry(file.source)}
                />
              ))}
            </ul>
          </>
        )}
        <div className="bulk-submit-row">
          <button type="button" className="button primary" onClick={bulk.publish} disabled={busy || !publishable || !destinationsReady}>
            <Send size={18} aria-hidden="true" />
            {publishable ? `Publish ${reportCount(publishable)}` : "Publish selected"}
          </button>
        </div>
        {destinationHelp}
      </div>
    </div>
  );
}
