import { Check, ChevronDown, Plus, UserRound } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import type { GuardPreset, GuardProfile, ShiftGuards } from "../api";
import { groupGuardPresets, handoffLabel, matchesPreset, presetLabel } from "../guards/presets";
import "./guard-switcher.css";

export function GuardSwitcher({
  assignment,
  profiles,
  presets,
  loading,
  error,
  disabled,
  onRetry,
  onEdit,
  onNewProfile,
  onNewPreset,
}: {
  assignment: ShiftGuards | null;
  profiles: GuardProfile[];
  presets: GuardPreset[];
  loading: boolean;
  error: string;
  disabled: boolean;
  onRetry: () => void;
  onEdit: (preset?: GuardPreset) => void;
  onNewProfile: () => void;
  onNewPreset: (profile: GuardProfile) => void;
}) {
  const panelId = useId();
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const filter = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const name = assignment?.saved ? assignment.details.onDuty : "Choose a preset";
  const triggerLabel = assignment?.saved
    ? `Guard profiles. On duty for the selected shift: ${assignment.details.onDuty}`
    : assignment ? "Guard profiles. No guard details saved for this shift" : "Guard profiles";
  const query = search.toLowerCase().trim();
  const groups = groupGuardPresets(profiles, presets).map((group) => {
    if (!query || group.profile.name.toLowerCase().includes(query)) return group;
    return {
      ...group,
      presets: group.presets.filter((preset) => presetLabel(preset).toLowerCase().includes(query)),
    };
  }).filter((group) => !query || group.profile.name.toLowerCase().includes(query) || group.presets.length > 0);

  useEffect(() => {
    if (!open) return;
    function outside(event: PointerEvent) {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    }
    document.addEventListener("pointerdown", outside);
    filter.current?.focus();
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  function edit(preset?: GuardPreset) {
    trigger.current?.focus();
    setOpen(false);
    onEdit(preset);
  }

  function createProfile() {
    trigger.current?.focus();
    setOpen(false);
    onNewProfile();
  }

  function createPreset(profile: GuardProfile) {
    trigger.current?.focus();
    setOpen(false);
    onNewPreset(profile);
  }

  return (
    <div
      className="guard-switcher"
      ref={root}
      onBlur={(event) => {
        if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && open) {
          event.stopPropagation();
          trigger.current?.focus();
          setOpen(false);
        }
      }}
    >
      <button
        ref={trigger}
        type="button"
        className="button guard-switcher-trigger"
        aria-label={triggerLabel}
        aria-expanded={open}
        aria-controls={panelId}
        title={triggerLabel}
        disabled={disabled}
        onClick={() => {
          setSearch("");
          setOpen(!open);
        }}
      >
        <span className="guard-avatar"><UserRound size={17} aria-hidden="true" /></span>
        <span className="guard-switcher-copy"><small>Guard profiles</small><strong>{name}</strong></span>
        <ChevronDown className="guard-switcher-chevron" size={15} aria-hidden="true" />
      </button>
      <section id={panelId} className="guard-switcher-panel" aria-label="Saved guard profiles" hidden={!open}>
        <header>
          <strong>Guard profiles</strong>
          <input
            ref={filter}
            type="search"
            aria-label="Find a guard or preset"
            placeholder="Find a guard or preset"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </header>
        <div className="guard-switcher-results">
          {loading ? <p role="status">Loading guard profiles…</p> : error ? (
            <div>
              <p role="alert">Could not load guard profiles or presets. {error}</p>
              <button className="button small" type="button" onClick={onRetry}>Try again</button>
            </div>
          ) : groups.length ? groups.map(({ profile, presets: profilePresets }) => (
            <div className="guard-switcher-group" key={profile.id} role="group" aria-label={profile.name}>
              <div className="guard-switcher-group-heading">
                <p className="guard-switcher-name">{profile.name}</p>
                <button className="guard-switcher-add" type="button" aria-haspopup="dialog"
                  aria-label={`Add a preset for ${profile.name}`} disabled={disabled} onClick={() => createPreset(profile)}>
                  <Plus size={14} aria-hidden="true" /> Add preset
                </button>
              </div>
              {profilePresets.map((preset) => {
                const linked = assignment?.saved && assignment.presetId === preset.id;
                const active = linked && matchesPreset(assignment, preset);
                return (
                  <button className="guard-switcher-option" type="button" key={preset.id}
                    aria-haspopup="dialog" disabled={disabled} onClick={() => edit(preset)}>
                    <span><strong>{preset.name || "Saved preset"}</strong>
                      <small>{handoffLabel(preset)}</small>
                      {preset.wordFolder && <small title={preset.wordFolder}>{preset.wordFolder}</small>}
                    </span>
                    {active ? (
                      <span className="guard-switcher-active"><Check size={14} aria-hidden="true" /> Applied</span>
                    ) : linked ? (
                      <span className="guard-switcher-active guard-switcher-snapshot"
                        title="This shift has saved details or a folder that differ from this preset">
                        Saved snapshot<span className="sr-only">: this shift has saved details or a folder that differ from this preset</span>
                      </span>
                    ) : null}
                  </button>
                );
              })}
              {!profilePresets.length && <p className="guard-switcher-empty">No presets yet.</p>}
            </div>
          )) : <p>{query ? "No matching guards or presets." : "No guard profiles yet. Create one to save presets."}</p>}
        </div>
        <div className="guard-switcher-footer">
          <button className="button small" type="button" aria-haspopup="dialog" disabled={disabled || loading || Boolean(error)} onClick={createProfile}>
            <Plus size={15} aria-hidden="true" /> New guard profile
          </button>
          <button className="button small" type="button" aria-haspopup="dialog" disabled={disabled} onClick={() => edit()}>
            Guard details and presets
          </button>
        </div>
      </section>
    </div>
  );
}
