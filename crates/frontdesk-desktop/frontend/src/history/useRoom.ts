import { useLayoutEffect, type RefObject } from "react";

/**
 * Marks History's view as short or tiny. Media queries see the window's size,
 * not the room left after the text size zoom, so this measures the view itself.
 */
export function useRoom(child: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const view = child.current?.parentElement;
    if (!view) return;
    const measure = () => {
      // A hidden page has no size; keep what it had.
      if (view.clientHeight) {
        view.dataset.room = view.clientHeight < 330 ? "tiny" : view.clientHeight < 500 ? "short" : "";
      }
    };
    const observer = new ResizeObserver(measure);
    observer.observe(view);
    measure();
    return () => observer.disconnect();
  }, []);
}
