import { useId, useLayoutEffect, useRef, type MouseEvent, type ReactNode } from "react";
import { X } from "lucide-react";
import "./modal.css";

interface ModalProps {
  title: string;
  children: ReactNode;
  onClose: () => void;
  className?: string;
}

// Native ::backdrop clicks target the dialog itself, just like clicks on its padding.
function isBackdrop(event: MouseEvent<HTMLDialogElement>) {
  if (event.target !== event.currentTarget) return false;
  const { left, top, right, bottom } = event.currentTarget.getBoundingClientRect();
  return event.clientX < left || event.clientX >= right || event.clientY < top || event.clientY >= bottom;
}

// The native dialog contains focus. Restore the opener explicitly after React
// removes the dialog, since removal does not consistently restore it itself.
export function Modal({ title, children, onClose, className }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const backdropRef = useRef<HTMLDivElement>(null);
  const pressedOutside = useRef(false);
  const titleId = useId();
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  useLayoutEffect(() => {
    const dialog = ref.current;
    const opener = document.activeElement as HTMLElement | null;
    if (!dialog) return;

    // Older macOS WebViews do not implement showModal. Keep the dialog usable
    // there too, with a backdrop and the same keyboard containment as native.
    let removeFallbackListeners = () => {};
    try {
      if (typeof dialog.showModal !== "function") throw new Error("Native dialogs unavailable");
      dialog.showModal();
    } catch {
      dialog.setAttribute("open", "");
      dialog.dataset.modalFallback = "true";
      if (backdropRef.current) backdropRef.current.hidden = false;

      const focusable = () => Array.from(dialog.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
      )).filter((element) => element.getClientRects().length > 0);
      const focusFirst = () => {
        const first = focusable()[0];
        if (first) first.focus();
        else {
          dialog.tabIndex = -1;
          dialog.focus();
        }
      };
      const onKeyDown = (event: KeyboardEvent) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          closeRef.current();
        } else if (event.key === "Tab") {
          const items = focusable();
          const index = items.indexOf(document.activeElement as HTMLElement);
          if (!items.length) {
            event.preventDefault();
            focusFirst();
          } else if (event.shiftKey && index <= 0) {
            event.preventDefault();
            items[items.length - 1].focus();
          } else if (!event.shiftKey && (index === -1 || index === items.length - 1)) {
            event.preventDefault();
            items[0].focus();
          }
        }
      };
      const onFocus = (event: FocusEvent) => {
        if (!dialog.contains(event.target as Node)) focusFirst();
      };
      document.addEventListener("keydown", onKeyDown, true);
      document.addEventListener("focusin", onFocus, true);
      removeFallbackListeners = () => {
        document.removeEventListener("keydown", onKeyDown, true);
        document.removeEventListener("focusin", onFocus, true);
      };
      focusFirst();
    }
    return () => {
      removeFallbackListeners();
      if (dialog.open && typeof dialog.close === "function") dialog.close();
      else dialog.removeAttribute("open");
      if (opener?.isConnected) opener.focus();
    };
  }, []);
  return (
    <>
      <div ref={backdropRef} className="modal-fallback-backdrop" hidden aria-hidden="true" onClick={onClose} />
      <dialog
        ref={ref}
        className={className}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onPointerDown={(event) => {
          pressedOutside.current = event.isPrimary && event.button === 0 && isBackdrop(event);
        }}
        onPointerCancel={() => { pressedOutside.current = false; }}
        onClick={(event) => {
          // A drag that starts inside the dialog should never dismiss it.
          const dismiss = pressedOutside.current && isBackdrop(event);
          pressedOutside.current = false;
          if (dismiss) onClose();
        }}
        onCancel={(event) => {
          event.preventDefault();
          closeRef.current();
        }}
      >
        <div className="modal-head">
          <h2 id={titleId}>{title}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label="Close dialog"
            onClick={onClose}
          >
            <X size={18} />
          </button>
        </div>
        {children}
      </dialog>
    </>
  );
}
