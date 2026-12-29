import { FilePlus2, FileText, Send, X } from "lucide-react";
import type { ReactNode } from "react";
import { fileName, type BulkPublishControl } from "../publication/useBulkPublish";
import { PublicationResults } from "./PublicationResults";

export function BulkPublish({ bulk, busy, destinationsReady, destinationHelp }: {
  bulk: BulkPublishControl;
  busy: boolean;
  destinationsReady: boolean;
  destinationHelp: ReactNode;
}) {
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
            {bulk.sources.length ? "Add files" : "Choose Word files"}
          </button>
        </div>
        {bulk.pickerError && <p className="form-error" role="alert">{bulk.pickerError}</p>}
        {bulk.sources.length > 0 && (
          <>
            <div className="bulk-selection-heading">
              <h3>{bulk.sources.length} selected</h3>
              <button type="button" className="text-button" onClick={bulk.clear} disabled={busy}>Clear selection</button>
            </div>
            <ul className="selected-reports" aria-label="Selected Word reports" tabIndex={0}>
              {bulk.sources.map((source) => (
                <li key={source}>
                  <FileText size={18} aria-hidden="true" />
                  <span title={source}>{fileName(source)}</span>
                  <button type="button" className="icon-button" aria-label={`Remove ${fileName(source)}`} onClick={() => bulk.removeFile(source)} disabled={busy}>
                    <X size={17} aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
        <div className="bulk-submit-row">
          <button type="button" className="button primary" onClick={bulk.publish} disabled={busy || !bulk.sources.length || !destinationsReady}>
            <Send size={18} aria-hidden="true" />
            {bulk.sources.length ? `Publish ${bulk.sources.length} ${bulk.sources.length === 1 ? "report" : "reports"}` : "Publish selected"}
          </button>
        </div>
        {destinationHelp}
      </div>
      {bulk.results.length > 0 && (
        <PublicationResults results={bulk.results} busy={busy} onRetry={(index) => bulk.retry(bulk.results[index].source)} />
      )}
    </div>
  );
}
