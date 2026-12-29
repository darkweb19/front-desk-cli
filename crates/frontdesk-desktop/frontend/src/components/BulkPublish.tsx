import { ChevronDown, CircleAlert, CircleCheck, Clock3, FilePlus2, FileText, LoaderCircle, Plus, RotateCw, Send, X } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { attentionFirst, canPublish, countFiles, folderLabels, type BulkFile } from "../publication/bulkFiles";
import type { BulkPublishControl } from "../publication/useBulkPublish";
import { useFileDrop } from "../publication/useFileDrop";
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
  onRemove: (button: HTMLButtonElement) => void;
  onRetry: () => void;
}) {
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  // Choosing a finished file again starts it over, so its details start closed too.
  if (open && file.state === "ready") setOpen(false);
  const { label, icon: Icon } = rowStates[file.state];
  const failed = file.state === "failed";
  const finished = failed || file.state === "published";
  // Buttons on files that share a name must say which folder they mean.
  const spoken = folder ? `${file.fileName} from ${folder}` : file.fileName;
  // A retried file keeps its full row at the top until the retry finishes.
  const retrying = file.state === "publishing" && file.jobId !== null;
  return (
    <li className={`bulk-row ${file.state}${retrying ? " retrying" : ""}`}>
      <Icon className="bulk-row-icon" size={17} aria-hidden="true" />
      {failed && <span className="sr-only">{label}</span>}
      <span className="bulk-row-text">
        <span className="bulk-row-title">
          <span className="bulk-row-name" title={file.source}>{file.fileName}</span>
          {folder && <span className="bulk-row-folder">{folder}</span>}
        </span>
        {failed
          ? <span className="bulk-row-reason">{file.detail}</span>
          : <span className="bulk-row-state">{label}</span>}
      </span>
      {failed && file.jobId !== null && (
        <button type="button" className="button" aria-label={`Retry ${spoken}`} onClick={onRetry} disabled={busy}>
          <RotateCw size={15} aria-hidden="true" /> <span>Retry</span>
        </button>
      )}
      {canPublish(file) && (
        <button
          type="button"
          className="icon-button"
          data-remove
          aria-label={`Remove ${spoken}`}
          onClick={(event) => onRemove(event.currentTarget)}
          disabled={busy}
        >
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
            aria-label={`Details for ${spoken}`}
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

export function BulkPublish({ bulk, active, busy, destinationsReady, destinationHelp }: {
  bulk: BulkPublishControl;
  active: boolean;
  busy: boolean;
  destinationsReady: boolean;
  destinationHelp: ReactNode;
}) {
  const { files, addError } = bulk;
  const publishable = files.filter(canPublish).length;
  const hasPublished = files.some((file) => file.state === "published");
  const folders = folderLabels(files);
  const listRef = useRef<HTMLUListElement>(null);
  const chooseRef = useRef<HTMLButtonElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  const awaitingFirstFiles = useRef(false);

  // These actions remove or disable the control that was used, so each one
  // moves focus on rather than letting it fall back to the document body.
  function publish() {
    listRef.current?.focus();
    bulk.publish();
  }

  function retry(source: string) {
    listRef.current?.focus();
    bulk.retry(source);
  }

  function remove(source: string, button: HTMLButtonElement) {
    const removeButtons = () => [...(listRef.current?.querySelectorAll<HTMLButtonElement>("[data-remove]") ?? [])];
    const index = removeButtons().indexOf(button);
    flushSync(() => bulk.removeFile(source));
    const left = removeButtons();
    (left[index] ?? left[index - 1] ?? listRef.current ?? chooseRef.current)?.focus();
  }

  function clear() {
    flushSync(bulk.clear);
    (listRef.current ?? chooseRef.current)?.focus();
  }

  function chooseFirstFiles() {
    awaitingFirstFiles.current = true;
    bulk.chooseFiles();
  }

  // This screen is only mounted in the Bulk Word step, so being on the Reports page
  // is the one condition left for accepting drops.
  const dragging = useFileDrop(active, (paths) => {
    const focused = document.activeElement;
    flushSync(() => bulk.dropFiles(paths));
    // The first files replace the empty state, and a finished file loses its buttons
    // when it starts over. Move focus on only if that took away the control in use.
    if (focused && !focused.isConnected) (files.length ? listRef : addRef).current?.focus();
  });

  // The picker returns later, and the button that opened it goes with the empty state.
  useEffect(() => {
    if (!files.length || !awaitingFirstFiles.current) return;
    awaitingFirstFiles.current = false;
    // Focus is still on the body only if the user has not moved it anywhere else.
    if (document.activeElement === document.body) addRef.current?.focus();
  }, [files.length]);

  const notices = (
    <>
      {addError && <p className="form-error" role="alert">{addError}</p>}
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
            <button type="button" className="button" onClick={clear} disabled={busy}>
              {hasPublished ? "Clear published" : "Clear"}
            </button>
            <button ref={addRef} type="button" className="button" onClick={bulk.chooseFiles} disabled={busy}>
              <Plus size={16} aria-hidden="true" /> Add files
            </button>
            {publishable > 0 && (
              <button type="button" className="button primary" onClick={publish} disabled={busy || !destinationsReady}>
                <Send size={16} aria-hidden="true" /> Publish {reportCount(publishable)}
              </button>
            )}
          </div>
        )}
      </div>
      {files.length > 0 ? (
        <>
          {notices}
          <ul ref={listRef} className="bulk-list" aria-label="Word reports" tabIndex={0}>
            {attentionFirst(files).map((file) => (
              <BulkFileRow
                key={file.source}
                file={file}
                folder={folders.get(file.source)}
                busy={busy}
                onRemove={(button) => remove(file.source, button)}
                onRetry={() => retry(file.source)}
              />
            ))}
          </ul>
        </>
      ) : (
        <div className="bulk-empty">
          <header className="publication-heading">
            <h2>Publish Word reports in bulk</h2>
            <p>Choose dated Word files named <code>YYYYMMDDn.docx</code>, where <code>n</code> is the shift number. The original files stay in place. Choose the files or drop them here.</p>
          </header>
          <button ref={chooseRef} type="button" className="button primary" onClick={chooseFirstFiles} disabled={busy}>
            <FilePlus2 size={18} aria-hidden="true" /> Choose Word files
          </button>
          {notices}
        </div>
      )}
      {dragging && (
        <div className="bulk-drop-overlay" aria-hidden="true">
          <span>
            <FilePlus2 size={28} />
            Drop Word files to add them
          </span>
        </div>
      )}
    </div>
  );
}
