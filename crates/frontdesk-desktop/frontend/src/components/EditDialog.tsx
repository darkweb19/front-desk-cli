import { useState, type FormEvent } from "react";
import type { Activity, Note, Template } from "../api";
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
  onClose,
  onSave,
}: {
  target: EditTarget;
  busy: boolean;
  error: string;
  onClose: () => void;
  onSave: (message: string, time: string, name: string) => void;
}) {
  const [message, setMessage] = useState(target.row.message);
  const [name, setName] = useState(
    target.kind === "template" ? target.row.name : "",
  );
  const [time, setTime] = useState("");
  function submit(event: FormEvent) {
    event.preventDefault();
    onSave(message, time, name);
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
                value={name}
                onChange={(event) => setName(event.target.value)}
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
              value={message}
              onChange={(event) => setMessage(event.target.value)}
            />
          </label>
          {target.kind === "activity" && (
            <label className="field">
              <span>
                Change time <span className="field-hint">(optional)</span>
              </span>
              <input
                value={time}
                onChange={(event) => setTime(event.target.value)}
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
            onClick={onClose}
            disabled={busy}
          >
            Cancel
          </button>
          <button
            className="button primary"
            disabled={
              busy ||
              !message.trim() ||
              (target.kind === "template" && !name.trim())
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
  busy,
  error,
  onClose,
  onConfirm,
}: {
  target: DeleteTarget;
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
