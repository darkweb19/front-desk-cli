import { Clock3, Pencil, Plus, Trash2 } from "lucide-react";
import { type FormEvent, type RefObject } from "react";
import type { Activity as ActivityRow, ShiftView } from "../api";
import "./Activity.css";

interface CaptureProps {
  view: ShiftView | null;
  draft: string;
  setDraft: (value: string) => void;
  time: string;
  setTime: (value: string) => void;
  onSubmit: () => void;
  busy: boolean;
  ready: boolean;
  inputRef: RefObject<HTMLInputElement | null>;
  quick?: boolean;
}

export function Capture({
  view,
  draft,
  setDraft,
  time,
  setTime,
  onSubmit,
  busy,
  ready,
  inputRef,
  quick = false,
}: CaptureProps) {
  function submit(event: FormEvent) {
    event.preventDefault();
    onSubmit();
  }
  return (
    <section
      className={`capture activity-capture ${quick ? "capture-quick" : ""}`}
      aria-labelledby="capture-heading"
    >
      {!quick && (
        <div className="capture-title">
          <div>
            <h2 id="capture-heading">Add an activity</h2>
            <p>Capture the details while they’re fresh.</p>
          </div>
          <span className="shortcut">Enter to save</span>
        </div>
      )}
      {quick && (
        <h2 id="capture-heading" className="sr-only">
          Add an activity
        </h2>
      )}
      <form className="capture-form" onSubmit={submit}>
        <label className="capture-message">
          <span className="sr-only">Activity description</span>
          <input
            ref={inputRef}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            placeholder="What happened during the shift?"
            disabled={!ready || busy}
            autoComplete="off"
          />
        </label>
        <label className="capture-time">
          <Clock3 size={17} aria-hidden="true" />
          <span className="sr-only">Optional activity time, in HH:MM format</span>
          <input
            value={time}
            onChange={(event) => setTime(event.target.value)}
            placeholder="HH:MM"
            title="Optional time, for example 14:30"
            aria-describedby="capture-time-help"
            disabled={!ready || busy}
            autoComplete="off"
          />
        </label>
        <button
          className="button primary capture-submit"
          type="submit"
          disabled={!ready || busy || !draft.trim()}
        >
          <Plus size={17} />
          {busy ? "Saving…" : "Add activity"}
        </button>
      </form>
      <div className="capture-foot">
        <span>
          {view ? `Saving to ${view.label}` : "Loading the selected shift…"}
        </span>
        <span id="capture-time-help">Optional time · HH:MM or date and time with offset</span>
      </div>
    </section>
  );
}

export function ActivityTimeline({
  activities,
  busy,
  onEdit,
  onDelete,
  className = "",
}: {
  className?: string;
  activities: ActivityRow[];
  busy: boolean;
  onEdit: (activity: ActivityRow) => void;
  onDelete: (activity: ActivityRow) => void;
}) {
  return (
    <section className={`content-section ${className}`} aria-labelledby="timeline-heading">
      <div className="section-heading">
        <div>
          <h2 id="timeline-heading">Activity timeline</h2>
          <p>Entries for the selected shift, in time order.</p>
        </div>
        <span className="count-pill">
          {activities.length} {activities.length === 1 ? "entry" : "entries"}
        </span>
      </div>
      {activities.length ? (
        <ol className="timeline" tabIndex={0} aria-labelledby="timeline-heading">
          {activities.map((activity) => (
            <li key={activity.id} className="timeline-row">
              <div className="timeline-time">{activity.time}</div>
              <div className="timeline-marker" aria-hidden="true">
                <span />
              </div>
              <p title={activity.message}>{activity.message}</p>
              <div className="row-actions">
                <button
                  className="icon-button"
                  title="Edit activity"
                  aria-label={`Edit activity ${activity.message}`}
                  disabled={busy}
                  onClick={() => onEdit(activity)}
                >
                  <Pencil size={16} />
                </button>
                <button
                  className="icon-button danger-icon"
                  title="Delete activity"
                  aria-label={`Delete activity ${activity.message}`}
                  disabled={busy}
                  onClick={() => onDelete(activity)}
                >
                  <Trash2 size={16} />
                </button>
              </div>
            </li>
          ))}
        </ol>
      ) : (
        <div className="empty-state">
          <div className="empty-icon">
            <ClipboardIcon />
          </div>
          <h3>No activities yet</h3>
          <p>Add the first activity above to start this shift’s timeline.</p>
        </div>
      )}
    </section>
  );
}

function ClipboardIcon() {
  return <Clock3 size={20} />;
}
