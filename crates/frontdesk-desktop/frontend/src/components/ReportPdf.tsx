import { ChevronLeft, ChevronRight, Scan, ZoomIn } from "lucide-react";
import {
  getDocument,
  GlobalWorkerOptions,
  type PDFDocumentProxy,
  type RenderTask,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { useEffect, useRef, useState } from "react";
import { api, errorText, type ReportPreview } from "../api";
import "./report-pdf.css";

GlobalWorkerOptions.workerSrc = workerUrl;

export default function ReportPdf({
  preview,
  onError,
}: {
  preview: ReportPreview;
  onError: (message: string) => void;
}) {
  const [pdf, setPdf] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(1);
  const [fitPage, setFitPage] = useState(false);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [renderedPage, setRenderedPage] = useState(0);
  const stage = useRef<HTMLDivElement>(null);
  const paper = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let cancelled = false;
    let task: ReturnType<typeof getDocument> | undefined;

    async function load() {
      let bytes: ArrayBuffer;
      try {
        bytes = await api.reportPreviewPdf(preview.shift, preview.previewId);
      } catch (error) {
        if (!cancelled) onError(errorText(error));
        return;
      }
      if (cancelled) return;
      try {
        task = getDocument({ data: new Uint8Array(bytes), useWasm: false });
        const document = await task.promise;
        if (!cancelled) setPdf(document);
      } catch {
        if (!cancelled) onError("Export the PDF to open it in your device’s PDF viewer.");
      }
    }

    void load();
    return () => {
      cancelled = true;
      void task?.destroy().catch(() => undefined);
    };
  }, [preview, onError]);

  useEffect(() => {
    const viewport = stage.current;
    if (!viewport) return;
    const observer = new ResizeObserver(([entry]) => {
      const width = Math.floor(entry.contentRect.width);
      const height = Math.floor(entry.contentRect.height);
      if (!width || !height) return;
      setSize((previous) =>
        previous.width === width && previous.height === height ? previous : { width, height },
      );
    });
    observer.observe(viewport);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const target = paper.current;
    if (!pdf || !target || size.width <= 0 || size.height <= 0) return;
    let cancelled = false;
    let task: RenderTask | undefined;

    async function render(document: PDFDocumentProxy, output: HTMLDivElement) {
      try {
        const pdfPage = await document.getPage(page);
        if (cancelled) return;
        const original = pdfPage.getViewport({ scale: 1 });
        const fitWidth = Math.min(size.width, 860) / original.width;
        const scale = fitPage ? Math.min(fitWidth, size.height / original.height) : fitWidth;
        const viewport = pdfPage.getViewport({ scale });
        const pixels = Math.min(window.devicePixelRatio || 1, 2);
        const canvas = window.document.createElement("canvas");
        canvas.width = Math.max(1, Math.ceil(viewport.width * pixels));
        canvas.height = Math.max(1, Math.ceil(viewport.height * pixels));
        canvas.style.width = `${viewport.width}px`;
        canvas.style.height = `${viewport.height}px`;
        canvas.setAttribute("role", "img");
        canvas.setAttribute("aria-label", `Report PDF page ${page} of ${document.numPages}`);
        task = pdfPage.render({
          canvas,
          viewport,
          transform: [pixels, 0, 0, pixels, 0, 0],
        });
        await task.promise;
        if (cancelled) return;
        output.replaceChildren(canvas);
        setRenderedPage(page);
      } catch {
        if (!cancelled) onError("Export the PDF to open it in your device’s PDF viewer.");
      }
    }

    void render(pdf, target);
    return () => {
      cancelled = true;
      task?.cancel();
    };
  }, [pdf, page, fitPage, size, onError]);

  function changePage(next: number) {
    paper.current?.replaceChildren();
    stage.current?.scrollTo(0, 0);
    setPage(next);
  }

  return (
    <div className="report-pdf">
      <div className="pdf-toolbar" role="group" aria-label="PDF page controls">
        <div className="pdf-pagination">
          <button type="button" className="icon-button" aria-label="Previous PDF page"
            disabled={page <= 1} onClick={() => changePage(page - 1)}>
            <ChevronLeft size={17} aria-hidden="true" />
          </button>
          <span role="status">{pdf ? `Page ${page} of ${pdf.numPages}` : "Loading PDF…"}</span>
          <button type="button" className="icon-button" aria-label="Next PDF page"
            disabled={!pdf || page >= pdf.numPages} onClick={() => changePage(page + 1)}>
            <ChevronRight size={17} aria-hidden="true" />
          </button>
        </div>
        <button
          className="button small pdf-fit-button"
          type="button"
          disabled={!pdf}
          onClick={() => {
            stage.current?.scrollTo(0, 0);
            setFitPage(!fitPage);
          }}
        >
          {fitPage ? <ZoomIn size={15} aria-hidden="true" /> : <Scan size={15} aria-hidden="true" />}
          {fitPage ? "Fit width" : "Fit page"}
        </button>
      </div>
      <div className="pdf-stage" ref={stage} tabIndex={0} role="region" aria-label="Report PDF page">
        <div className="pdf-paper" ref={paper} />
        {page !== renderedPage && <p className="pdf-rendering" role="status">Rendering page…</p>}
      </div>
    </div>
  );
}
