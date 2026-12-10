import { Check, ChevronDown, UserRound } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import type { GuardPreset, ShiftGuards } from "../api";
import { groupGuardPresets, handoffLabel, matchesPreset, presetLabel } from "../guards/presets";
import "./guard-switcher.css";

export function GuardSwitcher({
  assignment,
  presets,
  loading,
  error,
  disabled,
  onRetry,
  onEdit,
}: {
  assignment: ShiftGuards | null;
  presets: GuardPreset[];
  loading: boolean;
  error: string;
  disabled: boolean;
  onRetry: () => void;
  onEdit: (preset?: GuardPreset) => void;
}) {
  const panelId = useId();
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const filter = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const name = assignment?.saved ? assignment.details.onDuty : "Choose a preset";
  const query = search.toLowerCase().trim();
  const groups = groupGuardPresets(presets.filter((preset) => presetLabel(preset).toLowerCase().includes(query)));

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
        aria-label="Guard profiles"
        aria-expanded={open}
        aria-controls={panelId}
        title={`Guard profiles · ${name}`}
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
          {presets.length > 6 && <input
            ref={filter}
            type="search"
            aria-label="Find a guard or preset"
            placeholder="Find a guard or preset"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />}
        </header>
        <div className="guard-switcher-results">
          {loading ? <p role="status">Loading presets…</p> : error ? (
            <div>
              <p role="alert">Could not load presets. {error}</p>
              <button className="button small" type="button" onClick={onRetry}>Try again</button>
            </div>
          ) : groups.length ? groups.map(({ name, presets }) => (
            <div key={name} role="group" aria-label={name}>
              <p className="guard-switcher-name">{name}</p>
              {presets.map((preset) => {
                const active = matchesPreset(assignment, preset);
                return (
                  <button className="guard-switcher-option" type="button" key={preset.id}
                    aria-haspopup="dialog" disabled={disabled} onClick={() => edit(preset)}>
                    <span>{handoffLabel(preset)}
                      {preset.wordFolder && <small title={preset.wordFolder}>{preset.wordFolder}</small>}
                    </span>
                    {active && <span className="guard-switcher-active"><Check size={14} aria-hidden="true" /> Applied</span>}
                  </button>
                );
              })}
            </div>
          )) : <p>{query ? "No matching guards or presets." : "No saved presets yet."}</p>}
        </div>
        <button className="button small" type="button" aria-haspopup="dialog" disabled={disabled} onClick={() => edit()}>
          Guard details and presets
        </button>
      </section>
    </div>
  );
}
