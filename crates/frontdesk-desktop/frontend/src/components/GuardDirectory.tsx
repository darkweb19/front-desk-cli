import { CalendarDays, Check, ChevronRight, Clock3, Folder, Pencil, Plus, Search, Trash2, UserPlus, UsersRound } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { shiftName, type GuardPreset, type GuardProfile, type Shift, type ShiftGuards } from "../api";
import { filterGuardPresets, handoffLabel, hoursLabel, presetLabel, presetStatus, profileInitials } from "../guards/presets";

export function GuardDirectory({
  shift, assignment, profiles, presets, listStatus, working, message, error,
  onNewProfile, onAdd, onEdit, onDelete, onReview, onShift,
}: {
  shift: Shift;
  assignment: ShiftGuards | null;
  profiles: GuardProfile[];
  presets: GuardPreset[];
  listStatus: ReactNode;
  working: boolean;
  message: string;
  error: string;
  onNewProfile: () => void;
  onAdd: (profile: GuardProfile) => void;
  onEdit: (preset: GuardPreset) => void;
  onDelete: (id: number) => void;
  onReview: (preset: GuardPreset) => void;
  onShift: () => void;
}) {
  const [search, setSearch] = useState("");
  const [removing, setRemoving] = useState<number | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const create = useRef<HTMLButtonElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const buttons = useRef(new Map<number, HTMLButtonElement>());
  const returnTo = useRef<number | null>(null);
  const groups = filterGuardPresets(profiles, presets, search);
  const count = groups.reduce((total, group) => total + group.presets.length, 0);

  useEffect(() => {
    (input.current ?? create.current)?.focus();
  }, [Boolean(listStatus)]);

  useEffect(() => {
    if (removing !== null && !presets.some(({ id }) => id === removing)) {
      setRemoving(null);
      input.current?.focus();
    } else if (removing !== null) {
      keep.current?.focus();
    } else {
      if (returnTo.current !== null) buttons.current.get(returnTo.current)?.focus();
      returnTo.current = null;
    }
  }, [removing, presets]);

  const addProfile = (
    <button type="button" ref={create} className="button primary" disabled={working} onClick={onNewProfile}>
      <UserPlus size={16} aria-hidden="true" /> New guard profile
    </button>
  );

  return (
    <div className="guard-form guard-directory">
      {listStatus || (profiles.length ? (
        <>
          <div className="guard-toolbar">
            <label className="guard-search">
              <Search size={17} aria-hidden="true" />
              <input type="search" ref={input} aria-label="Find a guard or preset" autoComplete="off"
                placeholder="Search guards and presets" value={search} readOnly={working}
                onChange={(event) => {
                  setSearch(event.target.value);
                  setRemoving(null);
                }} />
            </label>
            {addProfile}
          </div>
          <div className="guard-results-info">
            <p>Choose a preset to review the handoff.</p>
            <span role="status" aria-atomic="true">
              {groups.length} {groups.length === 1 ? "profile" : "profiles"} · {count} {count === 1 ? "preset" : "presets"}
            </span>
          </div>
          {groups.length ? <div className="guard-preset-groups">
            {groups.map(({ profile, presets: forGuard }) => (
              <section className="guard-preset-group" key={profile.id} aria-labelledby={`guard-profile-${profile.id}`}>
                <header>
                  <span className="guard-avatar" aria-hidden="true">{profileInitials(profile.name)}</span>
                  <h3 id={`guard-profile-${profile.id}`}>{profile.name}</h3>
                  <button type="button" className="text-button" aria-label={`Add a preset for ${profile.name}`}
                    disabled={working} onClick={() => onAdd(profile)}>
                    <Plus size={16} aria-hidden="true" /> Add preset
                  </button>
                </header>
                {!forGuard.length && <p>No presets yet.</p>}
                <ul className="guard-preset-list">
                  {forGuard.map((preset) => {
                    const label = presetLabel(preset);
                    const status = presetStatus(assignment, preset);
                    return (
                      <li key={preset.id}>
                        <button type="button" className="guard-preset-review" aria-label={`Review preset for ${label}${status ? ". " + status : ""}`}
                          disabled={working} onClick={() => onReview(preset)}>
                          <span className="guard-preset-copy">
                            <span className="guard-preset-title">
                              <strong>{preset.name || "Handoff"}</strong>
                              {status && <span className={status === "Applied" ? "guard-applied" : "guard-snapshot"}>
                                {status === "Applied" && <Check size={14} aria-hidden="true" />}{status}
                              </span>}
                            </span>
                            <span>{handoffLabel(preset)}</span>
                            <span className="guard-preset-hours">
                              <Clock3 size={14} aria-hidden="true" />{hoursLabel(preset)}
                            </span>
                            {preset.wordFolder && <span className="guard-preset-folder">
                              <Folder size={14} aria-hidden="true" /><code title={preset.wordFolder}>{preset.wordFolder}</code>
                            </span>}
                          </span>
                          <ChevronRight size={17} aria-hidden="true" />
                        </button>
                        {removing === preset.id ? (
                          <div className="guard-delete-confirm" role="group" aria-label={`Remove ${label}`}>
                            <div className="guard-delete-copy">
                              <strong>Remove {preset.name ? `“${preset.name}”` : "this preset"}?</strong>
                              <span>Saved shifts keep their details and folder.</span>
                            </div>
                            <div className="guard-delete-actions">
                              <button ref={keep} type="button" className="button" disabled={working}
                                onClick={() => { returnTo.current = preset.id; setRemoving(null); }}>Keep preset</button>
                              <button type="button" className="button danger" disabled={working}
                                onClick={() => onDelete(preset.id)}>Remove preset</button>
                            </div>
                          </div>
                        ) : (
                          <div className="guard-preset-actions">
                            <button type="button" className="icon-button" aria-label={`Edit preset for ${label}`}
                              title="Edit preset" disabled={working} onClick={() => onEdit(preset)}>
                              <Pencil size={16} aria-hidden="true" />
                            </button>
                            <button type="button" className="icon-button danger-icon" aria-label={`Remove preset for ${label}`}
                              ref={(element) => {
                                if (element) buttons.current.set(preset.id, element);
                                else buttons.current.delete(preset.id);
                              }}
                              title="Remove preset" disabled={working}
                              onClick={() => setRemoving(preset.id)}>
                              <Trash2 size={16} aria-hidden="true" />
                            </button>
                          </div>
                        )}
                      </li>
                    );
                  })}
                </ul>
              </section>
            ))}
          </div> : (
            <div className="guard-empty">
              <h3>No guards or presets found</h3>
              <p>Try a different guard, preset or handoff name.</p>
              <button type="button" className="button" onClick={() => { setSearch(""); input.current?.focus(); }}>
                Clear search
              </button>
            </div>
          )}
        </>
      ) : (
        <div className="guard-empty">
          <UsersRound size={32} aria-hidden="true" />
          <h3>Save your first handoff</h3>
          <p>Start with the on-duty guard. Add presets for the people they take over from and hand off to.</p>
          {addProfile}
        </div>
      ))}
      {message && <p className="guard-message" role="status">{message}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      <div className="modal-actions">
        <span className="guard-shift"><CalendarDays size={16} aria-hidden="true" />{shiftName(shift)}</span>
        <button type="button" className="button" disabled={working} onClick={onShift}>Shift details</button>
      </div>
    </div>
  );
}
