import assert from "node:assert/strict";
import test from "node:test";
import {
  dayName, groupByDay, monthName, newestShift, shiftsLabel, weekDays, weekName, weekRange, weekTitle, weekTotalLabel,
} from "../src/history/weeks.ts";

const row = (date, code) => ({ shift: { date, code } });

test("dates are read by their parts, whatever the computer's time zone", () => {
  const before = process.env.TZ;
  try {
    for (const zone of ["Pacific/Kiritimati", "Pacific/Pago_Pago", "America/Toronto"]) {
      process.env.TZ = zone;
      assert.equal(dayName("2026-12-31"), "Thu, Dec 31");
      assert.equal(dayName("2027-01-01"), "Fri, Jan 1");
      assert.equal(weekRange("2026-03-02", "2026-03-08"), "Mar 2–8");
    }
  } finally {
    if (before === undefined) delete process.env.TZ;
    else process.env.TZ = before;
  }
});

test("a range names the second month only when the week crosses into it", () => {
  assert.equal(weekRange("2026-12-07", "2026-12-13"), "Dec 7–13");
  assert.equal(weekRange("2026-12-28", "2027-01-03"), "Dec 28–Jan 3");
  assert.equal(weekTitle({ start: "2026-11-02", end: "2026-11-08", weeksAgo: 8 }), "Nov 2 – 8");
  assert.equal(weekTitle({ start: "2025-11-03", end: "2025-11-09", weeksAgo: 60 }), "Nov 3 – 9, 2025");
});

test("weeks are named by how far they are from this one", () => {
  assert.deepEqual([0, 1, 2, 3, 8, -1, -3].map(weekName), [
    "This week", "Last week", "2 weeks ago", "3 weeks ago", "8 weeks ago", "Next week", "In 3 weeks",
  ]);
  assert.equal(shiftsLabel(1), "1 shift");
  assert.equal(shiftsLabel(0), "0 shifts");
});

test("a week's total says when no shift has records", () => {
  assert.deepEqual([13, 1, 0].map(weekTotalLabel), ["13 shifts", "1 shift", "No shifts recorded"]);
});

test("a month row lists seven days and marks the other month's", () => {
  assert.equal(monthName("2026-11"), "November 2026");
  const days = weekDays("2026-12-28", "2026-12");
  assert.deepEqual(days.map((day) => day.day), [28, 29, 30, 31, 1, 2, 3]);
  assert.deepEqual(days.map((day) => day.inMonth), [true, true, true, true, false, false, false]);
});

test("rows are grouped by day in the order given", () => {
  const rows = [row("2027-01-01", 1), row("2027-01-01", 2), row("2026-12-31", 2)];
  assert.deepEqual(groupByDay(rows).map((day) => [day.date, day.rows.length]), [["2027-01-01", 2], ["2026-12-31", 1]]);
  assert.deepEqual(groupByDay([]), []);
});

const recorded = (date, code, counts = { activityCount: 1 }) => ({ ...row(date, code), ...counts });

test("the newest shift is the highest code of the newest day", () => {
  const rows = [recorded("2027-01-01", 1), recorded("2027-01-01", 3), recorded("2026-12-31", 9)];
  assert.deepEqual(newestShift(rows), { date: "2027-01-01", code: 3 });
  assert.equal(newestShift([]), null);
});

test("a shift without records is never the newest one", () => {
  const empty = { activityCount: 0, noteCount: 0, publicationCount: 0, importedCount: 0 };
  const rows = [
    { ...row("2027-01-01", 1), ...empty },
    recorded("2026-12-31", 1, { ...empty, noteCount: 1 }),
    { ...row("2026-12-31", 3), ...empty },
  ];
  assert.deepEqual(newestShift(rows), { date: "2026-12-31", code: 1 });
  for (const counts of [{ publicationCount: 1 }, { importedCount: 1 }]) {
    assert.deepEqual(newestShift([recorded("2027-01-01", 2, { ...empty, ...counts })]), { date: "2027-01-01", code: 2 });
  }
  assert.equal(newestShift([{ ...row("2027-01-01", 1), ...empty }]), null);
});
