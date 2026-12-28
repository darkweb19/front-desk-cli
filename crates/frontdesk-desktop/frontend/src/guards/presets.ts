import type { GuardPreset, GuardProfile, ShiftGuards } from "../api";

export function handoffLabel(preset: GuardPreset) {
  return `From ${preset.details.relieved} · To ${preset.details.relieving}`;
}

export function hoursLabel(preset: GuardPreset) {
  return `${preset.details.startTime} to ${preset.details.endTime}`;
}

export function presetLabel(preset: GuardPreset) {
  return [preset.details.onDuty, preset.name, hoursLabel(preset), handoffLabel(preset)].filter(Boolean).join(" · ");
}

export function matchesPreset(assignment: ShiftGuards | null, preset: GuardPreset) {
  return assignment?.presetId === preset.id
    && assignment.details.onDuty === preset.details.onDuty
    && assignment.details.relieved === preset.details.relieved
    && assignment.details.relieving === preset.details.relieving
    && assignment.details.startTime === preset.details.startTime
    && assignment.details.endTime === preset.details.endTime
    && assignment.wordFolder === preset.wordFolder;
}

export function profileInitials(name: string) {
  const parts = name.trim().split(/\s+/);
  const initials = parts.length > 1 ? [parts[0], parts[parts.length - 1]] : parts;
  return initials.map((part) => Array.from(part)[0]).join("").toLocaleUpperCase();
}

export function presetStatus(assignment: ShiftGuards | null, preset: GuardPreset) {
  if (!assignment?.saved || assignment.presetId !== preset.id) return null;
  return matchesPreset(assignment, preset) ? "Applied" : "Saved snapshot";
}

export function groupGuardPresets(profiles: GuardProfile[], presets: GuardPreset[]) {
  const groups = new Map<number, { profile: GuardProfile; presets: GuardPreset[] }>(
    profiles.map((profile) => [profile.id, { profile, presets: [] }]),
  );
  for (const preset of presets) {
    groups.get(preset.profileId)?.presets.push(preset);
  }
  return [...groups.values()].sort((a, b) => a.profile.name.localeCompare(b.profile.name));
}

export function filterGuardPresets(profiles: GuardProfile[], presets: GuardPreset[], search: string) {
  const groups = groupGuardPresets(profiles, presets);
  const query = search.trim().toLowerCase();
  if (!query) return groups;

  const terms = query.split(/\s+/);
  const matches = (text: string) => terms.every((term) => text.includes(term));
  return groups.flatMap(({ profile, presets }) => {
    const name = profile.name.toLowerCase();
    if (matches(name)) return [{ profile, presets }];
    const filtered = presets.filter((preset) => {
      const { onDuty, relieved, relieving } = preset.details;
      return matches([name, preset.name, onDuty, relieved, relieving].join(" ").toLowerCase());
    });
    return filtered.length ? [{ profile, presets: filtered }] : [];
  });
}
