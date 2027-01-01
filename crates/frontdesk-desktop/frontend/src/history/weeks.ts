// Display rules for History by week. The host decides what a week is, which
// weeks exist and how many shifts they hold; this only words and groups them.
import type { HistoryRow, Shift } from "../api";
import { isEmptyRow } from "./shiftRecords.ts";

const months = [
  "January", "February", "March", "April", "May", "June",
  "July", "August", "September", "October", "November", "December",
];
const weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const dayMs = 24 * 60 * 60 * 1000;

/** A YYYY-MM-DD day as UTC midnight, so the computer's time zone cannot move it. */
function utc(date: string): Date {
  const [year, month, day] = date.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, day));
}

function monthDay(date: Date): string {
  return `${months[date.getUTCMonth()].slice(0, 3)} ${date.getUTCDate()}`;
}

/** "Thu, Dec 31" */
export function dayName(date: string): string {
  const day = utc(date);
  return `${weekdays[day.getUTCDay()]}, ${monthDay(day)}`;
}

/** "Dec 7–13", or "Dec 28–Jan 3" across two months. */
export function weekRange(start: string, end: string, dash = "–"): string {
  const from = utc(start);
  const to = utc(end);
  const last = from.getUTCMonth() === to.getUTCMonth() ? String(to.getUTCDate()) : monthDay(to);
  return `${monthDay(from)}${dash}${last}`;
}

/** The heading over a week's shifts. Weeks far from today also say their year. */
export function weekTitle(week: { start: string; end: string; weeksAgo: number }): string {
  const range = weekRange(week.start, week.end, " – ");
  return Math.abs(week.weeksAgo) > 26 ? `${range}, ${utc(week.end).getUTCFullYear()}` : range;
}

export function weekName(weeksAgo: number): string {
  if (weeksAgo === 0) return "This week";
  if (weeksAgo === 1) return "Last week";
  if (weeksAgo === -1) return "Next week";
  return weeksAgo > 0 ? `${weeksAgo} weeks ago` : `In ${-weeksAgo} weeks`;
}

export function shiftsLabel(count: number): string {
  return `${count} ${count === 1 ? "shift" : "shifts"}`;
}

/** A week's total over its list. `count` is its shifts with records. */
export function weekTotalLabel(count: number): string {
  return count ? shiftsLabel(count) : "No shifts recorded";
}

/** "November 2026" for "2026-11". */
export function monthName(month: string): string {
  const [year, number] = month.split("-").map(Number);
  return `${months[number - 1]} ${year}`;
}

/** The seven days from a week's Monday, marked when they fall in the month shown. */
export function weekDays(start: string, month: string): { day: number; inMonth: boolean }[] {
  const first = utc(start).getTime();
  return Array.from({ length: 7 }, (_, index) => {
    const date = new Date(first + index * dayMs);
    return { day: date.getUTCDate(), inMonth: date.toISOString().slice(0, 7) === month };
  });
}

/** Rows that are already in order, split where the date changes. */
export function groupByDay<T extends { shift: { date: string } }>(rows: T[]): { date: string; rows: T[] }[] {
  const days: { date: string; rows: T[] }[] = [];
  for (const row of rows) {
    const day = days[days.length - 1];
    if (day?.date === row.shift.date) day.rows.push(row);
    else days.push({ date: row.shift.date, rows: [row] });
  }
  return days;
}

/**
 * The latest shift of a week that has records: the newest day, then the highest
 * shift code. History opens no other shift by itself.
 */
export function newestShift(rows: HistoryRow[]): Shift | null {
  let newest: Shift | null = null;
  for (const row of rows) {
    const { shift } = row;
    if (isEmptyRow(row)) continue;
    if (!newest || shift.date > newest.date || (shift.date === newest.date && shift.code > newest.code)) {
      newest = shift;
    }
  }
  return newest;
}
