import { ChevronRight, UsersRound } from "lucide-react";
import type { ShiftGuards } from "../api";
import { profileInitials } from "../guards/presets";
import "./guard-switcher.css";

export function GuardSwitcher({
  assignment,
  disabled,
  onOpen,
}: {
  assignment: ShiftGuards | null;
  disabled: boolean;
  onOpen: () => void;
}) {
  const guard = assignment?.saved ? assignment.details.onDuty : "";
  const label = guard ? `Guard profiles. On duty for the selected shift: ${guard}` : "Guard profiles";
  return (
    <button type="button" className="button guard-switcher" aria-label={label} title={label}
      aria-haspopup="dialog" disabled={disabled} onClick={onOpen}>
      <span className="guard-avatar" aria-hidden="true">
        {guard ? profileInitials(guard) : <UsersRound size={18} />}
      </span>
      <span className="guard-switcher-copy">
        <strong>Guard profiles</strong>
        <small>{guard || "Choose a preset"}</small>
      </span>
      <ChevronRight className="guard-switcher-chevron" size={16} aria-hidden="true" />
    </button>
  );
}
