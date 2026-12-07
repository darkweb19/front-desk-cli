import { FileText, FileWarning, LoaderCircle } from "lucide-react";
import { lazy, Suspense, useCallback, useState } from "react";
import type { ReportPreview } from "../api";

const ReportPdf = lazy(() => import("./ReportPdf"));

export function PreviewLoading() {
  return (
    <div className="report-preview-placeholder" role="status">
      <LoaderCircle size={24} className="preview-spinner" aria-hidden="true" />
      <p>Preparing report preview…</p>
    </div>
  );
}

export function ReportPreviewPane({
  preview,
  onExport,
}: {
  preview: ReportPreview;
  onExport: () => void;
}) {
  const [showText, setShowText] = useState(false);
  const [pdfFailed, setPdfFailed] = useState(false);
  const showFallback = useCallback(() => setPdfFailed(true), []);
  const canShowPdf = preview.pdfAvailable && !pdfFailed;

  return (
    <section className="preview-pane" aria-label="Report preview">
      <div className="report-preview-heading">
        <div>
          <h2>{showText || !canShowPdf ? "Report text" : "PDF preview"}</h2>
          {canShowPdf && !showText && <p>Uses the same file as PDF export.</p>}
        </div>
        <div className="report-preview-actions">
          {canShowPdf && (
            <button className="button small" type="button" onClick={() => setShowText(!showText)}>
              {showText ? "Show PDF" : "Read text"}
            </button>
          )}
          {preview.canGenerate && (
            <button className="button primary small" type="button" onClick={onExport}>
              Export options
            </button>
          )}
        </div>
      </div>
      {!canShowPdf && (
        <div className="pdf-unavailable" role="status">
          <FileWarning size={18} aria-hidden="true" />
          <p>
            <strong>PDF preview unavailable.</strong>{" "}
            {pdfFailed
              ? "Export the PDF to open it in your device’s PDF viewer."
              : preview.pdfError ?? "Check the saved activities and refresh the preview."}
            {!pdfFailed && preview.canGenerate && " Word export is available."}
          </p>
        </div>
      )}
      {showText || !canShowPdf ? (
        <pre className="preview-text" aria-label="Report text" tabIndex={0}>{preview.text}</pre>
      ) : (
        <Suspense fallback={<PreviewLoading />}>
          <ReportPdf preview={preview} onError={showFallback} />
        </Suspense>
      )}
    </section>
  );
}

export function PreviewEmpty({ onRefresh }: { onRefresh: () => void }) {
  return (
    <div className="report-preview-placeholder">
      <FileText size={26} aria-hidden="true" />
      <h2>Preview unavailable</h2>
      <button className="button" type="button" onClick={onRefresh}>Try again</button>
    </div>
  );
}
