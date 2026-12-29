import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";

/**
 * Passes files dropped on the window to `onDrop` while enabled, and returns whether
 * files are being dragged over it. Tauri's events are used because HTML drop events
 * carry no file paths.
 */
export function useFileDrop(enabled: boolean, onDrop: (paths: string[]) => void): boolean {
  const [dragging, setDragging] = useState(false);
  const latestDrop = useRef(onDrop);
  latestDrop.current = onDrop;

  useEffect(() => {
    if (!enabled) return;
    let stopped = false;
    let unlisten: (() => void) | undefined;

    async function listen() {
      const stop = await getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (stopped || payload.type === "over") return;
        // Nothing behind an open dialog accepts files.
        const blocked = document.querySelector("dialog[open]") !== null;
        if (payload.type === "enter") {
          // Dragged text arrives without paths.
          setDragging(!blocked && payload.paths.length > 0);
          return;
        }
        setDragging(false);
        if (payload.type === "drop" && !blocked && payload.paths.length) latestDrop.current(payload.paths);
      });
      // The listeners may only be ready after this effect has been torn down.
      if (stopped) stop();
      else unlisten = stop;
    }

    // A failure is not reported: the file picker still works without dropping.
    void listen().catch(() => {});
    return () => {
      stopped = true;
      unlisten?.();
      setDragging(false);
    };
  }, [enabled]);

  return dragging;
}
