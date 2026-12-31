import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

/** Fit a whole number of rows into the available pane, keeping its controls fixed. */
export function PaginatedList<T>({
  items,
  renderItem,
  label,
  listClassName,
  ordered = false,
  offset = 0,
  hasPreviousPage = false,
  hasNextPage = false,
  onPreviousPage,
  onNextPage,
  disabled = false,
  resetKey = "",
}: {
  items: T[];
  renderItem: (item: T) => ReactNode;
  label: string;
  listClassName: string;
  ordered?: boolean;
  offset?: number;
  hasPreviousPage?: boolean;
  hasNextPage?: boolean;
  onPreviousPage?: () => void;
  onNextPage?: () => void;
  disabled?: boolean;
  resetKey?: string;
}) {
  const pane = useRef<HTMLDivElement>(null);
  const pendingPage = useRef<"first" | "last" | null>(null);
  const previousOffset = useRef(offset);
  const previousResetKey = useRef(resetKey);
  const [capacity, setCapacity] = useState(1);
  const [start, setStart] = useState(0);

  useLayoutEffect(() => {
    const element = pane.current;
    if (!element) return;
    const measure = () => {
      // A hidden pane has no size. Keep the rows it had, so the row to return
      // to is still there when the pane is shown again.
      if (!element.clientHeight) return;
      const rowHeight = parseFloat(getComputedStyle(element).getPropertyValue("--page-item-height")) || 52;
      setCapacity(Math.max(1, Math.floor((element.clientHeight - 36) / rowHeight)));
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    if (previousOffset.current !== offset || previousResetKey.current !== resetKey) {
      setStart(pendingPage.current === "last" ? Math.max(0, items.length - capacity) : 0);
      pendingPage.current = null;
      previousOffset.current = offset;
      previousResetKey.current = resetKey;
    } else {
      setStart((current) => Math.min(current, Math.max(0, items.length - 1)));
    }
  }, [offset, resetKey, items.length, capacity]);

  const first = Math.min(start, Math.max(0, items.length - 1));
  const visible = items.slice(first, first + capacity).map(renderItem);
  const showPrevious = first > 0 || hasPreviousPage;
  const showNext = first + capacity < items.length || hasNextPage;
  const list = ordered ? (
    <ol className={listClassName}>{visible}</ol>
  ) : (
    <ul className={listClassName}>{visible}</ul>
  );

  return (
    <div className="paged-list" ref={pane}>
      {list}
      {(showPrevious || showNext) && (
        <nav className="pagination list-pagination" aria-label={`${label} pages`}>
          <button className="button small" disabled={disabled || !showPrevious} onClick={() => {
            if (first > 0) setStart(Math.max(0, first - capacity));
            else if (onPreviousPage) { pendingPage.current = "last"; onPreviousPage(); }
          }}>Previous</button>
          <span>{offset + first + 1}–{offset + first + visible.length}{!hasNextPage && ` of ${offset + items.length}`}</span>
          <button className="button small" disabled={disabled || !showNext} onClick={() => {
            if (first + capacity < items.length) setStart(first + capacity);
            else if (onNextPage) { pendingPage.current = "first"; onNextPage(); }
          }}>Next</button>
        </nav>
      )}
    </div>
  );
}
