import { Pencil, Plus, Trash2 } from "lucide-react";
import { useState, type FormEvent } from "react";
import type { Note, ShiftGuards, Template } from "../api";
import { pasteTable } from "../tableClipboard";
import { PaginatedList } from "./PaginatedList";

export function Handover({
  assignment,
  notes,
  draft,
  setDraft,
  busy,
  ready,
  onAdd,
  onEdit,
  onDelete,
}: {
  assignment: ShiftGuards | null;
  notes: Note[];
  draft: string;
  setDraft: (value: string) => void;
  busy: boolean;
  ready: boolean;
  onAdd: () => void;
  onEdit: (note: Note) => void;
  onDelete: (note: Note) => void;
}) {
  const [pane, setPane] = useState<"compose" | "saved">("compose");
  function submit(event: FormEvent) {
    event.preventDefault();
    onAdd();
  }
  return (
    <>
      <header className="page-heading">
        <div>
          <h1>Handover</h1>
          <p>Leave the next shift the details they need.</p>
        </div>
      </header>
      <div className="compact-pane-tabs" aria-label="Handover views">
        <button type="button" aria-pressed={pane === "compose"} onClick={() => setPane("compose")}>New note</button>
        <button type="button" aria-pressed={pane === "saved"} onClick={() => setPane("saved")}>Saved notes ({notes.length})</button>
      </div>
      <form className={`editor-panel ${pane !== "compose" ? "compact-pane-hidden" : ""}`} onSubmit={submit}>
        <label className="field">
          <span className="handover-recipient">
            New handover note{assignment && (
              <> for <bdi>{assignment.details.relieving}</bdi>{!assignment.saved && " (template default)"}</>
            )}
          </span>
          <textarea
            rows={3}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onPaste={(event) => pasteTable(event, setDraft)}
            placeholder="What should the next shift know?"
            disabled={!ready || busy}
          />
        </label>
        <div className="form-footer">
          <span>Notes are saved with the selected shift.</span>
          <button
            className="button primary"
            disabled={!ready || busy || !draft.trim()}
          >
            <Plus size={16} /> Add note
          </button>
        </div>
      </form>
      <section className={`content-section ${pane !== "saved" ? "compact-pane-hidden" : ""}`}>
        <div className="section-heading">
          <div>
            <h2>Handover notes</h2>
            <p>Saved notes for this shift.</p>
          </div>
          <span className="count-pill">
            {notes.length} {notes.length === 1 ? "note" : "notes"}
          </span>
        </div>
        {notes.length ? (
          <PaginatedList items={notes} label="Handover note" listClassName="plain-list"
          renderItem={(note) => (<li key={note.id}>
                <p title={note.message}>{note.message}</p>
                <div className="row-actions">
                  <button
                    className="icon-button"
                    aria-label={`Edit note ${note.message}`}
                    title="Edit note"
                    onClick={() => onEdit(note)}
                    disabled={busy}
                  >
                    <Pencil size={16} />
                  </button>
                  <button
                    className="icon-button danger-icon"
                    aria-label={`Delete note ${note.message}`}
                    title="Delete note"
                    onClick={() => onDelete(note)}
                    disabled={busy}
                  >
                    <Trash2 size={16} />
                  </button>
                </div>
              </li>)} />
        ) : (
          <div className="empty-state compact">
            <h3>No handover notes</h3>
            <p>Add a note when there is something to pass on.</p>
          </div>
        )}
      </section>
    </>
  );
}

export function Templates({
  templates,
  name,
  setName,
  message,
  setMessage,
  busy,
  ready,
  onAdd,
  onUse,
  onEdit,
  onDelete,
}: {
  templates: Template[];
  name: string;
  setName: (value: string) => void;
  message: string;
  setMessage: (value: string) => void;
  busy: boolean;
  ready: boolean;
  onAdd: () => void;
  onUse: (template: Template) => void;
  onEdit: (template: Template) => void;
  onDelete: (template: Template) => void;
}) {
  const [pane, setPane] = useState<"compose" | "saved">("compose");
  function submit(event: FormEvent) {
    event.preventDefault();
    onAdd();
  }
  return (
    <>
      <header className="page-heading">
        <div>
          <h1>Templates</h1>
          <p>Keep frequently used activity text close at hand.</p>
        </div>
      </header>
      <div className="compact-pane-tabs" aria-label="Template views">
        <button type="button" aria-pressed={pane === "compose"} onClick={() => setPane("compose")}>New template</button>
        <button type="button" aria-pressed={pane === "saved"} onClick={() => setPane("saved")}>Saved templates ({templates.length})</button>
      </div>
      <form className={`editor-panel ${pane !== "compose" ? "compact-pane-hidden" : ""}`} onSubmit={submit}>
        <div className="template-fields">
          <label className="field">
            <span>Template name</span>
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="e.g. Patrol"
              disabled={!ready || busy}
            />
          </label>
          <label className="field">
            <span>Activity text</span>
            <input
              value={message}
              onChange={(event) => setMessage(event.target.value)}
              placeholder="Write the activity text"
              disabled={!ready || busy}
            />
          </label>
        </div>
        <div className="form-footer">
          <span>Using a template fills the activity field for review.</span>
          <button
            className="button primary"
            disabled={!ready || busy || !name.trim() || !message.trim()}
          >
            <Plus size={16} /> Add template
          </button>
        </div>
      </form>
      <section className={`content-section ${pane !== "saved" ? "compact-pane-hidden" : ""}`}>
        <div className="section-heading">
          <div>
            <h2>Saved templates</h2>
            <p>Available across shifts.</p>
          </div>
          <span className="count-pill">
            {templates.length}{" "}
            {templates.length === 1 ? "template" : "templates"}
          </span>
        </div>
        {templates.length ? (
          <PaginatedList items={templates} label="Template" listClassName="plain-list template-list"
          renderItem={(template) => (<li key={template.id}>
                <div>
                  <h3 title={template.name}>{template.name}</h3>
                  <p title={template.message}>{template.message}</p>
                </div>
                <div className="row-actions">
                  <button
                    className="button small"
                    onClick={() => onUse(template)}
                    disabled={!ready || busy}
                  >
                    Use
                  </button>
                  <button
                    className="icon-button"
                    aria-label={`Edit template ${template.name}`}
                    title="Edit template"
                    onClick={() => onEdit(template)}
                    disabled={busy}
                  >
                    <Pencil size={16} />
                  </button>
                  <button
                    className="icon-button danger-icon"
                    aria-label={`Delete template ${template.name}`}
                    title="Delete template"
                    onClick={() => onDelete(template)}
                    disabled={busy}
                  >
                    <Trash2 size={16} />
                  </button>
                </div>
              </li>)} />
        ) : (
          <div className="empty-state compact">
            <h3>No templates yet</h3>
            <p>Save activity text you use often.</p>
          </div>
        )}
      </section>
    </>
  );
}
