import assert from "node:assert/strict";
import test from "node:test";
import { filterGuardPresets, matchesPreset, presetLabel, presetStatus, profileInitials } from "../src/guards/presets.ts";

const profiles = [{ id: 1, name: "West" }, { id: 2, name: "East" }];
const morning = {
  id: 1, profileId: 1, name: "Morning",
  details: { onDuty: "West", relieved: "North", relieving: "South" },
  wordFolder: "",
};
const evening = {
  ...morning, id: 2, name: "Evening",
  details: { ...morning.details, relieved: "South", relieving: "East" },
};
const presets = [morning, evening];

test("clearing search restores alphabetized profiles, including those without presets", () => {
  const groups = filterGuardPresets(profiles, presets, "  ");
  assert.deepEqual(groups, [
    { profile: profiles[1], presets: [] },
    { profile: profiles[0], presets },
  ]);
  assert.deepEqual(filterGuardPresets(profiles, presets, "east"), [
    { profile: profiles[1], presets: [] },
    { profile: profiles[0], presets: [evening] },
  ]);
});

test("terms in any order must match a single handoff within the profile", () => {
  assert.deepEqual(filterGuardPresets(profiles, presets, " NORTH   west morn "), [
    { profile: profiles[0], presets: [morning] },
  ]);
  assert.deepEqual(filterGuardPresets(profiles, presets, "north evening"), []);
  assert.deepEqual(filterGuardPresets(profiles, presets, "west"), [{ profile: profiles[0], presets }]);
});

test("a partial name matches data without matching the static Relieved label", () => {
  assert.deepEqual(filterGuardPresets(profiles, presets, "eve"), [
    { profile: profiles[0], presets: [evening] },
  ]);
});

test("an applied preset must still match the shift's saved names and folder", () => {
  const saved = { saved: true, presetId: morning.id, details: morning.details, wordFolder: "" };
  assert.ok(matchesPreset(saved, morning));
  assert.equal(matchesPreset(saved, { ...morning, wordFolder: "/reports" }), false);
  assert.equal(matchesPreset(saved, { ...morning, details: evening.details }), false);
  assert.equal(matchesPreset({ ...saved, presetId: null }, morning), false);
});

test("profile initials use the first and last names and keep whole Unicode characters", () => {
  assert.equal(profileInitials("  north  by west "), "NW");
  assert.equal(profileInitials("south"), "S");
  assert.equal(profileInitials("𠮷 山"), "𠮷山");
});

test("preset labels distinguish the previous guard from the next guard", () => {
  assert.equal(presetLabel(morning), "West · Morning · From North · To South");
  assert.equal(presetLabel({ ...morning, name: "" }), "West · From North · To South");
});

test("preset status always describes the saved shift, including changed folders", () => {
  const saved = { saved: true, presetId: morning.id, details: morning.details, wordFolder: "" };
  assert.equal(presetStatus(saved, morning), "Applied");
  assert.equal(presetStatus({ ...saved, wordFolder: "/exports" }, morning), "Saved snapshot");
  assert.equal(presetStatus(saved, evening), null);
  assert.equal(presetStatus({ ...saved, saved: false }, morning), null);
  assert.equal(presetStatus(null, morning), null);
});
