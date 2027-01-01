import assert from "node:assert/strict";
import test from "node:test";
import {
  countsLabel, emptyShiftLabel, isEmptyRow, lookupState, needsLookup, publicationBadge, rowFromDetail, shiftRecords,
  weekFromDetail,
} from "../src/history/shiftRecords.ts";

const shift = { date: "2026-01-05", code: 3 };

function detail(extra = {}) {
  return { shift, activities: [], notes: [], publications: [], importedReports: [], ...extra };
}

function records(extra = {}) {
  return {
    guard: null, relieved: null, relievedBy: null, startTime: null, endTime: null, weather: null,
    activities: [], notes: [], ...extra,
  };
}

function report(id, fileName, value) {
  return { id, fileName, text: "Sample report text", records: value };
}

function row(extra = {}) {
  return {
    shift, activityCount: 0, noteCount: 0, publicationCount: 0, publishedCount: 0,
    importedCount: 0, reportActivityCount: 0, reportNoteCount: 0, ...extra,
  };
}

test("only a shift with no records and no imported report is looked up", () => {
  assert.equal(needsLookup(detail()), true);
  assert.equal(needsLookup(detail({ activities: [{ id: 1, time: "08:00", message: "Sample round" }] })), false);
  assert.equal(needsLookup(detail({ notes: [{ id: 1, message: "Sample note" }] })), false);
  assert.equal(needsLookup(detail({ importedReports: [report(1, "a.docx", null)] })), false);
});

test("a found or unneeded report reloads the shift, and other results are shown", () => {
  const result = { fileName: "a.docx", reason: "Sample reason", incomplete: true };
  assert.equal(lookupState({ ...result, status: "imported" }), null);
  assert.equal(lookupState({ ...result, status: "unneeded" }), null);
  assert.deepEqual(lookupState({ ...result, status: "missing" }), { kind: "missing", incomplete: true });
  assert.deepEqual(lookupState({ ...result, status: "unreadable" }), {
    kind: "unreadable", fileName: "a.docx", reason: "Sample reason",
  });
});

test("saved records fill the sections even when a report was imported", () => {
  const shown = shiftRecords(detail({
    notes: [{ id: 7, message: "Saved note" }],
    importedReports: [report(1, "a.docx", records({ guard: "Guard A", notes: ["Report note"] }))],
  }));
  assert.equal(shown.source, "saved");
  assert.deepEqual(shown.notes.map((note) => note.message), ["Saved note"]);
  assert.deepEqual(shown.facts, []);
});

test("the newest report with records supplies them", () => {
  const shown = shiftRecords(detail({
    importedReports: [
      report(3, "newest.pdf", null),
      report(2, "newer.docx", records({
        guard: "Guard A", startTime: "07:00", endTime: "15:00",
        activities: [{ time: "08:30", message: "Sample lobby inspection\nSecond line" }],
      })),
      report(1, "older.docx", records({ guard: "Guard B" })),
    ],
  }));
  assert.equal(shown.fileName, "newer.docx");
  assert.equal(shown.unsplit, false);
  assert.deepEqual(shown.facts, [
    { label: "Guard", value: "Guard A", missing: false },
    { label: "Shift time", value: "07:00–15:00", missing: false },
  ]);
  assert.equal(shown.activities[0].message, "Sample lobby inspection\nSecond line");
});

test("a report that could not be split is marked so its text is shown", () => {
  const shown = shiftRecords(detail({ importedReports: [report(1, "a.docx", null)] }));
  assert.equal(shown.unsplit, true);
  assert.equal(shown.fileName, "a.docx");
  assert.equal(shiftRecords(detail()).source, "none");
});

test("row counts say where the records come from", () => {
  assert.equal(countsLabel(row({ activityCount: 4, noteCount: 1 })), "4 activities · 1 note");
  assert.equal(countsLabel(row({ importedCount: 1, reportActivityCount: 1 })), "1 activity · 0 notes · from report file");
  assert.equal(countsLabel(row({ importedCount: 1, reportActivityCount: 1 }), false), "1 activity · 0 notes");
  assert.equal(countsLabel(row({ publicationCount: 1 })), "Report file");
  assert.equal(countsLabel(row({ importedCount: 1 })), "Report file");
});

test("a row is empty only when nothing was recorded, imported, or published", () => {
  assert.equal(isEmptyRow(row()), true);
  for (const count of ["activityCount", "noteCount", "publicationCount", "importedCount"]) {
    assert.equal(isEmptyRow(row({ [count]: 1 })), false, count);
  }
});

test("an empty row says whether its report is being looked for, unreadable, or not there", () => {
  const today = "2027-01-01";
  const now = { date: today, code: 1 };
  const earlier = { date: "2026-12-31", code: 3 };
  assert.equal(emptyShiftLabel(now, today, true, [now]), "Looking for report…");
  assert.equal(emptyShiftLabel(now, today, false, [now]), "Report can't be read");
  assert.equal(emptyShiftLabel(now, today, false, [earlier]), "No report yet");
  assert.equal(emptyShiftLabel(earlier, today, false, [{ date: earlier.date, code: 2 }]), "No report found");
});

test("the publication badge gives counts only for several jobs", () => {
  assert.deepEqual(publicationBadge(row()), { label: "Unpublished", tone: "none" });
  assert.deepEqual(publicationBadge(row({ publicationCount: 1, publishedCount: 1 })), { label: "Published", tone: "published" });
  assert.deepEqual(publicationBadge(row({ publicationCount: 1 })), { label: "Pending", tone: "pending" });
  assert.deepEqual(publicationBadge(row({ publicationCount: 2, publishedCount: 1 })), { label: "Pending · 1 of 2", tone: "pending" });
});

test("a loaded shift brings its row up to date", () => {
  const next = rowFromDetail(row({ publicationCount: 1 }), detail({
    importedReports: [report(1, "a.docx", records({ notes: ["Sample note"] }))],
    publications: [{ id: 1, fileName: "a.docx", stage: "Published and archived", canRetry: false }],
  }));
  assert.equal(next.importedCount, 1);
  assert.equal(next.reportNoteCount, 1);
  assert.equal(next.publishedCount, 1);
});

test("a week counts an empty shift once its report is loaded", () => {
  const other = row({ shift: { date: "2026-01-05", code: 1 }, activityCount: 2 });
  const week = { shiftCount: 1, rows: [other, row()] };
  const loaded = detail({ importedReports: [report(1, "a.docx", records({ notes: ["Sample note"] }))] });
  const next = weekFromDetail(week, loaded);
  assert.equal(next.shiftCount, 2);
  assert.equal(next.rows[1].reportNoteCount, 1);
  assert.equal(next.rows[0], other);
  assert.equal(weekFromDetail(next, loaded).shiftCount, 2);
});

function ownDetails(extra = {}) {
  return {
    guard: null, relieved: null, relievedBy: null, startTime: null, endTime: null,
    address: null, weather: null, ...extra,
  };
}

const saved = { activities: [{ id: 1, time: "08:00", message: "Sample round" }] };

test("a saved shift with all its details shows them in order, with the address", () => {
  const shown = shiftRecords(detail({
    ...saved,
    details: ownDetails({
      guard: "Guard A", relieved: "Guard B", relievedBy: "Guard C",
      startTime: "07:00", endTime: "15:00", address: "1 Sample Street", weather: "Sample weather",
    }),
  }));
  assert.equal(shown.source, "saved");
  assert.deepEqual(shown.facts, [
    { label: "Guard", value: "Guard A", missing: false },
    { label: "Relieved", value: "Guard B", missing: false },
    { label: "Relieved by", value: "Guard C", missing: false },
    { label: "Shift time", value: "07:00–15:00", missing: false },
    { label: "Weather", value: "Sample weather", missing: false },
    { label: "Address", value: "1 Sample Street", missing: false },
  ]);
});

test("a saved shift with nothing set shows placeholders and leaves out a missing address", () => {
  const shown = shiftRecords(detail({ ...saved, details: ownDetails() }));
  assert.deepEqual(shown.facts, [
    { label: "Guard", value: "Not set", missing: true },
    { label: "Relieved", value: "Not set", missing: true },
    { label: "Relieved by", value: "Not set", missing: true },
    { label: "Shift time", value: "Not set", missing: true },
    { label: "Weather", value: "Not recorded", missing: true },
  ]);
});

test("a saved shift with only one of its two times shows the shift time as not set", () => {
  const onlyStart = shiftRecords(detail({ ...saved, details: ownDetails({ startTime: "07:00" }) }));
  assert.deepEqual(onlyStart.facts.find((fact) => fact.label === "Shift time"), {
    label: "Shift time", value: "Not set", missing: true,
  });
  const onlyEnd = shiftRecords(detail({ ...saved, details: ownDetails({ endTime: "15:00" }) }));
  assert.equal(onlyEnd.facts.find((fact) => fact.label === "Shift time").value, "Not set");
});

test("a saved shift without details has no facts", () => {
  assert.deepEqual(shiftRecords(detail({ ...saved, details: null })).facts, []);
  assert.deepEqual(shiftRecords(detail({ ...saved })).facts, []);
});

test("an imported report shows its address, and leaves out what it does not state", () => {
  const withAddress = shiftRecords(detail({
    importedReports: [report(1, "a.docx", records({ guard: "Guard A", address: "1 Sample Street" }))],
  }));
  assert.deepEqual(withAddress.facts, [
    { label: "Guard", value: "Guard A", missing: false },
    { label: "Address", value: "1 Sample Street", missing: false },
  ]);
  const withoutAddress = shiftRecords(detail({
    importedReports: [report(1, "a.docx", records({ guard: "Guard A", weather: null }))],
  }));
  assert.deepEqual(withoutAddress.facts, [{ label: "Guard", value: "Guard A", missing: false }]);
});
