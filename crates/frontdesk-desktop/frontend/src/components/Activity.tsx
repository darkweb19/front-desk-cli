import { Clock3, Pencil, Plus, Search, Trash2, X } from "lucide-react";
import { useRef, useState, type FormEvent, type RefObject } from "react";
import type { Activity as ActivityRow, ShiftView } from "../api";
import { pasteTable } from "../tableClipboard";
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
  inputRef: RefObject<HTMLTextAreaElement | null>;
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
          <h2 id="capture-heading">Add an activity</h2>
          <span className="shortcut">Enter to save · Shift+Enter for a new line</span>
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
          <textarea
            ref={inputRef}
            rows={Math.min(draft.split("\n").length, 4)}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onPaste={(event) => pasteTable(event, setDraft)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey &&
                  !event.metaKey && !event.altKey && !event.nativeEvent.isComposing) {
                event.preventDefault();
                event.currentTarget.form?.requestSubmit();
              }
            }}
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
  const [query, setQuery] = useState("");
  const searchInput = useRef<HTMLInputElement>(null);
  const search = query.trim().toLocaleLowerCase();
  function clearSearch() {
    setQuery("");
    searchInput.current?.focus();
  }
  const visibleActivities = search
    ? activities.filter((activity) =>
        `${activity.time} ${activity.message}`.toLocaleLowerCase().includes(search),
      )
    : activities;

  return (
    <section className={`content-section activity-timeline ${className}`} aria-labelledby="timeline-heading">
      <div className="section-heading timeline-heading">
        <div className="timeline-title">
          <h2 id="timeline-heading">Activity timeline</h2>
          <span className="count-pill" aria-live="polite" aria-atomic="true">
            {search ? `${visibleActivities.length} of ` : ""}{activities.length} {activities.length === 1 ? "entry" : "entries"}
          </span>
        </div>
        {activities.length > 0 && (
          <div className="timeline-filter">
            <label className="timeline-search">
              <Search size={16} aria-hidden="true" />
              <span className="sr-only">Search activities by description or time</span>
              <input
                ref={searchInput}
                type="search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Find an activity"
              />
            </label>
            {query && (
              <button className="timeline-clear" type="button" onClick={clearSearch}>
                <X size={14} aria-hidden="true" /> Clear
              </button>
            )}
          </div>
        )}
      </div>
      {visibleActivities.length ? (
        <ol className="timeline" tabIndex={0} aria-labelledby="timeline-heading">
          {visibleActivities.map((activity) => (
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
      ) : search && activities.length ? (
        <div className="empty-state timeline-empty">
          <h3>No matching activities</h3>
          <p>Try a different description or time, or clear your search.</p>
          <button className="text-button" type="button" onClick={clearSearch}>Clear search</button>
        </div>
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
