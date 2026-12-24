import { ChevronLeft, ChevronRight, Scan, ZoomIn } from "lucide-react";
import {
  getDocument,
  GlobalWorkerOptions,
  type PDFDocumentProxy,
  type PDFPageProxy,
  type RenderTask,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, errorText, type ReportPreview } from "../api";
import "./report-pdf.css";

GlobalWorkerOptions.workerSrc = workerUrl;

type PageCanvasProps = {
  pdf: PDFDocumentProxy;
  pageNumber: number;
  isNearViewport: boolean;
  size: { width: number; height: number };
  pageSize: { width: number; height: number };
  fitPage: boolean;
  onRendered: (pageNumber: number) => void;
  onError: (message: string) => void;
};

function PageCanvas({
  pdf,
  pageNumber,
  isNearViewport,
  size,
  pageSize,
  fitPage,
  onRendered,
  onError,
}: PageCanvasProps) {
  const [page, setPage] = useState<PDFPageProxy | null>(null);
  const [rendered, setRendered] = useState(false);
  const canvasHost = useRef<HTMLDivElement>(null);
  const renderedViewport = useRef<ReturnType<PDFPageProxy["getViewport"]> | null>(null);

  useEffect(() => {
    setPage(null);
    setRendered(false);
    renderedViewport.current = null;
  }, [pdf, pageNumber]);

  useEffect(() => {
    if (!isNearViewport || page) return;
    let cancelled = false;

    void pdf.getPage(pageNumber).then(
      (documentPage) => {
        if (!cancelled) setPage(documentPage);
      },
      (error: unknown) => {
        if (!cancelled) onError(errorText(error));
      },
    );

    return () => {
      cancelled = true;
    };
  }, [pdf, pageNumber, page, isNearViewport, onError]);

  // A page that has not loaded yet is sized from page 1, so it takes the same space
  // as a loaded one and scroll positions hold when it arrives.
  const scale = useMemo(() => {
    if (size.width <= 0 || size.height <= 0) return 0;
    const original = page?.getViewport({ scale: 1 }) ?? pageSize;
    const fitWidth = Math.min(size.width, 860) / original.width;
    return fitPage ? Math.min(fitWidth, size.height / original.height) : fitWidth;
  }, [page, pageSize, size.width, size.height, fitPage]);
  const viewport = useMemo(
    () => (page && scale > 0 ? page.getViewport({ scale }) : null),
    [page, scale],
  );

  useEffect(() => {
    const output = canvasHost.current;
    if (!page || !viewport || !output || !isNearViewport || renderedViewport.current === viewport) return;
    const renderPage = page;
    const renderViewport = viewport;
    const renderOutput = output;
    let cancelled = false;
    let task: RenderTask | undefined;

    async function render() {
      try {
        const pixels = Math.min(window.devicePixelRatio || 1, 2);
        const canvas = window.document.createElement("canvas");
        canvas.width = Math.max(1, Math.ceil(renderViewport.width * pixels));
        canvas.height = Math.max(1, Math.ceil(renderViewport.height * pixels));
        canvas.style.width = `${renderViewport.width}px`;
        canvas.style.height = `${renderViewport.height}px`;
        canvas.setAttribute("role", "img");
        canvas.setAttribute("aria-label", `Report PDF page ${pageNumber} of ${pdf.numPages}`);
        task = renderPage.render({
          canvas,
          viewport: renderViewport,
          transform: [pixels, 0, 0, pixels, 0, 0],
        });
        await task.promise;
        if (cancelled) return;
        renderOutput.replaceChildren(canvas);
        renderedViewport.current = renderViewport;
        setRendered(true);
        onRendered(pageNumber);
      } catch {
        if (!cancelled) onError("Export the PDF to open it in your device’s PDF viewer.");
      }
    }

    void render();
    return () => {
      cancelled = true;
      task?.cancel();
    };
  }, [page, viewport, isNearViewport, pageNumber, pdf.numPages, onRendered, onError]);

  return (
    <div
      className="pdf-page"
      data-page-number={pageNumber}
      style={scale > 0 ? {
        width: viewport?.width ?? pageSize.width * scale,
        minHeight: viewport?.height ?? pageSize.height * scale,
      } : undefined}
      role="group"
      aria-label={`PDF page ${pageNumber}`}
    >
      <div className="pdf-canvas-host" ref={canvasHost} />
      {!rendered && <span className="pdf-page-placeholder" aria-hidden="true">Loading page {pageNumber}…</span>}
    </div>
  );
}

export default function ReportPdf({
  preview,
  onError,
}: {
  preview: ReportPreview;
  onError: (message: string) => void;
}) {
  const [pdf, setPdf] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(1);
  const [nearPages, setNearPages] = useState<Set<number>>(() => new Set([1]));
  const [fitPage, setFitPage] = useState(false);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [pageSize, setPageSize] = useState({ width: 612, height: 792 });
  const [renderedPages, setRenderedPages] = useState<Set<number>>(() => new Set());
  const stage = useRef<HTMLDivElement>(null);
  const paper = useRef<HTMLDivElement>(null);
  const scrollingToPage = useRef<number | null>(null);
  const arrival = useRef<number | undefined>(undefined);

  useEffect(() => {
    let cancelled = false;
    let task: ReturnType<typeof getDocument> | undefined;

    async function load() {
      setPdf(null);
      setPage(1);
      setNearPages(new Set([1]));
      setRenderedPages(new Set());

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
        const first = (await document.getPage(1)).getViewport({ scale: 1 });
        if (cancelled) return;
        setPageSize({ width: first.width, height: first.height });
        setPdf(document);
      } catch {
        if (!cancelled) onError("Export the PDF to open it in your device’s PDF viewer.");
      }
    }

    void load();
    return () => {
      cancelled = true;
      void task?.destroy().catch(() => undefined);
    };
  }, [preview.shift.date, preview.shift.code, preview.previewId, onError]);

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
    const root = stage.current;
    const sheet = paper.current;
    const pages = sheet?.querySelectorAll<HTMLElement>(".pdf-page");
    if (!pdf || !root || !sheet || !pages?.length) return;

    const renderObserver = new IntersectionObserver(
      (entries) => {
        setNearPages((previous) => {
          const next = new Set(previous);
          for (const entry of entries) {
            const pageNumber = Number((entry.target as HTMLElement).dataset.pageNumber);
            if (!Number.isInteger(pageNumber)) continue;
            if (entry.isIntersecting) next.add(pageNumber);
            else next.delete(pageNumber);
          }
          return next;
        });
      },
      { root, rootMargin: "180px 0px", threshold: 0 },
    );
    // Measure on every scroll: intersection thresholds alone leave the counter
    // behind when a page is much taller than the stage.
    const showMostVisiblePage = () => {
      if (scrollingToPage.current !== null) return;
      const view = root.getBoundingClientRect();
      const heights = Array.from(pages, (element) => {
        const box = element.getBoundingClientRect();
        return Math.max(0, Math.min(box.bottom, view.bottom) - Math.max(box.top, view.top));
      });
      const most = Math.max(...heights);
      if (most <= 0) return;
      // A tie keeps the current page, such as when two whole pages fit the stage.
      setPage((current) => (heights[current - 1] >= most - 1 ? current : heights.indexOf(most) + 1));
    };
    // A window resize or a fit change can move pages without a scroll.
    const layoutObserver = new ResizeObserver(showMostVisiblePage);
    layoutObserver.observe(root);
    layoutObserver.observe(sheet);

    const arrive = () => {
      const requested = scrollingToPage.current;
      scrollingToPage.current = null;
      if (requested === null) return;
      // A resize on the way moves the pages, and then the view decides the number.
      const top = pageScrollTop(requested);
      if (top !== null && Math.abs(root.scrollTop - top) >= 2) showMostVisiblePage();
    };
    const onScroll = () => {
      window.clearTimeout(arrival.current);
      if (scrollingToPage.current === null) showMostVisiblePage();
      // WebKit may lack scrollend, so a short pause marks the arrival.
      else arrival.current = window.setTimeout(arrive, 200);
    };
    const onUserInput = () => { scrollingToPage.current = null; };
    const userInputs = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
    root.addEventListener("scroll", onScroll, { passive: true });
    for (const type of userInputs) root.addEventListener(type, onUserInput, { passive: true });

    for (const element of pages) renderObserver.observe(element);
    return () => {
      renderObserver.disconnect();
      layoutObserver.disconnect();
      window.clearTimeout(arrival.current);
      scrollingToPage.current = null;
      root.removeEventListener("scroll", onScroll);
      for (const type of userInputs) root.removeEventListener(type, onUserInput);
    };
  }, [pdf]);

  const handleRendered = useCallback((pageNumber: number) => {
    setRenderedPages((previous) => {
      if (previous.has(pageNumber)) return previous;
      const next = new Set(previous);
      next.add(pageNumber);
      return next;
    });
  }, []);

  function pageScrollTop(pageNumber: number) {
    const viewport = stage.current;
    const pageElement = paper.current?.querySelector<HTMLElement>(
      `[data-page-number="${pageNumber}"]`,
    );
    if (!viewport || !pageElement) return null;
    const top = Math.max(0, pageElement.offsetTop - 12);
    return Math.min(top, viewport.scrollHeight - viewport.clientHeight);
  }

  function scrollToPage(pageNumber: number, behavior: ScrollBehavior) {
    const viewport = stage.current;
    const top = pageScrollTop(pageNumber);
    if (!viewport || top === null) return;
    // A pause timer left by the last scroll must not end the hold on this one.
    window.clearTimeout(arrival.current);
    // Hold the requested number until the scroll arrives, so that another
    // Previous or Next counts from it and not from a page passed on the way.
    scrollingToPage.current = Math.abs(viewport.scrollTop - top) >= 1 ? pageNumber : null;
    setPage(pageNumber);
    viewport.scrollTo({ top, behavior });
  }

  function goToPage(next: number) {
    if (!pdf || next < 1 || next > pdf.numPages) return;
    const behavior = window.matchMedia("(prefers-reduced-motion: reduce)").matches
      ? "auto"
      : "smooth";
    scrollToPage(next, behavior);
  }

  function toggleFit() {
    const targetPage = page;
    setFitPage((current) => !current);
    requestAnimationFrame(() => {
      scrollToPage(targetPage, "auto");
    });
  }

  return (
    <div className="report-pdf">
      <div className="pdf-toolbar" role="group" aria-label="PDF page controls">
        <div className="pdf-pagination">
          <button type="button" className="icon-button" aria-label="Previous PDF page"
            disabled={!pdf || page <= 1} onClick={() => goToPage(page - 1)}>
            <ChevronLeft size={17} aria-hidden="true" />
          </button>
          <span role="status">{pdf ? `Page ${page} of ${pdf.numPages}` : "Loading PDF…"}</span>
          <button type="button" className="icon-button" aria-label="Next PDF page"
            disabled={!pdf || page >= pdf.numPages} onClick={() => goToPage(page + 1)}>
            <ChevronRight size={17} aria-hidden="true" />
          </button>
        </div>
        <button
          className="button small pdf-fit-button"
          type="button"
          disabled={!pdf}
          onClick={toggleFit}
        >
          {fitPage ? <ZoomIn size={15} aria-hidden="true" /> : <Scan size={15} aria-hidden="true" />}
          {fitPage ? "Fit width" : "Fit page"}
        </button>
      </div>
      <div className="pdf-stage" ref={stage} tabIndex={0} role="region" aria-label="Report PDF pages">
        <div className="pdf-paper" ref={paper}>
          {pdf && Array.from({ length: pdf.numPages }, (_, index) => {
            const pageNumber = index + 1;
            return (
              <PageCanvas
                key={pageNumber}
                pdf={pdf}
                pageNumber={pageNumber}
                isNearViewport={nearPages.has(pageNumber)}
                size={size}
                pageSize={pageSize}
                fitPage={fitPage}
                onRendered={handleRendered}
                onError={onError}
              />
            );
          })}
        </div>
        {pdf && !renderedPages.has(page) && (
          <p className="pdf-rendering" role="status">Rendering page {page}…</p>
        )}
      </div>
    </div>
  );
}
