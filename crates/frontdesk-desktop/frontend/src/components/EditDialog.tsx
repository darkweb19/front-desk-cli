import { type FormEvent } from "react";
import type { Activity, DraftEdit, Note, Template } from "../api";
import { pasteTable } from "../tableClipboard";
import { Modal } from "./Modal";

export type EditTarget =
  | { kind: "activity"; row: Activity }
  | { kind: "note"; row: Note }
  | { kind: "template"; row: Template };
export type DeleteTarget = EditTarget;

export function EditDialog({
  target,
  busy,
  error,
  onChange,
  onClose,
  onDiscard,
  onChangeShift,
  onSave,
}: {
  target: DraftEdit;
  busy: boolean;
  error: string;
  onChange: (target: DraftEdit) => void;
  onClose: () => void;
  onDiscard: () => void;
  onChangeShift: () => void;
  onSave: (message: string, time: string, name: string) => void;
}) {
  function submit(event: FormEvent) {
    event.preventDefault();
    onSave(target.message, target.time, target.name);
  }
  return (
    <Modal
      title={`Edit ${target.kind === "note" ? "handover note" : target.kind}`}
      onClose={onClose}
      className="fixed-actions-dialog"
    >
      <form className="modal-form fixed-actions-form" onSubmit={submit}>
        <div className="modal-fields">
          {target.kind === "template" && (
            <label className="field">
              <span>Template name</span>
              <input
                autoFocus
                value={target.name}
                onChange={(event) => onChange({ ...target, name: event.target.value })}
                disabled={busy}
              />
            </label>
          )}
          <label className="field">
            <span>
              {target.kind === "template"
                ? "Activity text"
                : target.kind === "note"
                  ? "Handover note"
                  : "Activity"}
            </span>
            <textarea
              aria-label={
                target.kind === "template"
                  ? "Activity text"
                  : target.kind === "note"
                    ? "Handover note"
                    : "Activity"
              }
              autoFocus={target.kind !== "template"}
              rows={3}
              value={target.message}
              onChange={(event) => onChange({ ...target, message: event.target.value })}
              onPaste={(event) => pasteTable(event, (message) => onChange({ ...target, message }))}
              disabled={busy}
            />
          </label>
          {target.kind === "activity" && (
            <label className="field">
              <span>
                Change time <span className="field-hint">(optional)</span>
              </span>
              <input
                value={target.time}
                onChange={(event) => onChange({ ...target, time: event.target.value })}
                disabled={busy}
                placeholder="Leave blank to keep the current time"
              />
              <small>Use HH:MM or a date and time with an offset.</small>
            </label>
          )}
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
        </div>
        <div className="modal-actions">
          <button
            type="button"
            className="button"
            onClick={onDiscard}
            disabled={busy}
          >
            Discard edit
          </button>
          <button type="button" className="button" onClick={onChangeShift} disabled={busy}>
            Change shift
          </button>
          <button type="button" className="button" onClick={onClose} disabled={busy}>
            Save for later
          </button>
          <button
            className="button primary"
            disabled={
              busy ||
              !target.message.trim() ||
              (target.kind === "template" && !target.name.trim())
            }
          >
            {busy ? "Saving…" : "Save changes"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

export function DeleteDialog({
  target,
  hasEdit,
  busy,
  error,
  onClose,
  onConfirm,
}: {
  target: DeleteTarget;
  hasEdit: boolean;
  busy: boolean;
  error: string;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const label =
    target.kind === "template" ? target.row.name : target.row.message;
  return (
    <Modal
      title={`Delete ${target.kind === "note" ? "handover note" : target.kind}?`}
      onClose={onClose}
      className="fixed-actions-dialog"
    >
      <div className="modal-form fixed-actions-form">
        <div className="modal-fields">
          <p>This will permanently delete:</p>
          <blockquote>{label}</blockquote>
          {hasEdit && <p>Deleting this item will also discard its saved edit.</p>}
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
        </div>
        <div className="modal-actions">
          <button
            className="button"
            autoFocus
            onClick={onClose}
            disabled={busy}
          >
            Cancel
          </button>
          <button className="button danger" onClick={onConfirm} disabled={busy}>
            {busy ? "Deleting…" : "Delete"}
          </button>
        </div>
      </div>
    </Modal>
  );
}
