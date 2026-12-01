// Due dates and repeat rules as the core stores them: a due value is local
// "YYYY-MM-DD" or "YYYY-MM-DDTHH:MM"; a repeat rule is "daily", "weekdays",
// "weekly:mon", "monthly:15" or "every:3". The core checks and applies them
// (src-tauri/src/schedule.rs); this file only reads them and offers choices.

const pad = (n: number) => String(n).padStart(2, "0");
const DAY = 24 * 60 * 60 * 1000;

export const datePart = (due: string) => due.slice(0, 10);
export const timePart = (due: string) => (due.length > 10 ? due.slice(11, 16) : "");

const ymd = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const hm = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;
const join = (date: string, time: string) => (time ? `${date}T${time}` : date);

function toDate(due: string): Date {
  const [y, m, d] = datePart(due).split("-").map(Number);
  const [h, min] = timePart(due) ? timePart(due).split(":").map(Number) : [0, 0];
  return new Date(y, m - 1, d, h, min);
}

/** Whole days from today to the due date. Negative means an earlier day. */
function daysAway(due: string, now: Date): number {
  const a = toDate(datePart(due)).getTime();
  const b = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  return Math.round((a - b) / DAY);
}

export function isOverdue(due: string, now = new Date()): boolean {
  return timePart(due) ? toDate(due).getTime() < now.getTime() : daysAway(due, now) < 0;
}

/** "4 pm", "9:30 am" */
function clock(time: string): string {
  const [h, m] = time.split(":").map(Number);
  const hour = h % 12 || 12;
  return `${hour}${m ? `:${pad(m)}` : ""} ${h < 12 ? "am" : "pm"}`;
}

/** "Today 4 pm", "Tomorrow", "Wed", "Fri 4 Dec" */
export function dueLabel(due: string, now = new Date()): string {
  const days = daysAway(due, now);
  const d = toDate(due);
  const day =
    days === 0
      ? "Today"
      : days === 1
        ? "Tomorrow"
        : days === -1
          ? "Yesterday"
          : days > 1 && days < 7
            ? d.toLocaleDateString("en-GB", { weekday: "short" })
            : d.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });
  return timePart(due) ? `${day} ${clock(timePart(due))}` : day;
}

const WEEKDAYS: Record<string, string> = {
  mon: "Monday",
  tue: "Tuesday",
  wed: "Wednesday",
  thu: "Thursday",
  fri: "Friday",
  sat: "Saturday",
  sun: "Sunday",
};

function ordinal(n: number): string {
  const tens = n % 100;
  const suffix = tens > 10 && tens < 14 ? "th" : (["th", "st", "nd", "rd"][n % 10] ?? "th");
  return `${n}${suffix}`;
}

/** "Every Monday", "Every 3 days" */
export function repeatLabel(repeat: string): string {
  const [kind, arg] = repeat.split(":");
  if (kind === "daily") return "Every day";
  if (kind === "weekdays") return "Weekdays";
  if (kind === "weekly") return `Every ${WEEKDAYS[arg] ?? "week"}`;
  if (kind === "monthly") return `Monthly on the ${ordinal(Number(arg))}`;
  if (kind === "every") return `Every ${arg} days`;
  return "Repeats";
}

/** The choices in the todo menu. A bare "weekly" or "monthly" takes its day from the due date. */
export const REPEAT_CHOICES: { rule: string | null; name: string }[] = [
  { rule: null, name: "Does not repeat" },
  { rule: "daily", name: "Every day" },
  { rule: "weekdays", name: "Weekdays" },
  { rule: "weekly", name: "Every week" },
  { rule: "monthly", name: "Every month" },
];

/** A day `days` from today, keeping the time the todo already has. */
export function dayFromNow(days: number, current?: string | null, now = new Date()): string {
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + days);
  return join(ymd(d), current ? timePart(current) : "");
}

/** Three hours from now, on the next half hour, but never past 11:30 pm so it stays today.
 *  Matches `later_today` in the core, which the notification's button uses. */
export function laterToday(now = new Date()): string {
  const d = new Date(now.getTime() + 3 * 60 * 60 * 1000);
  d.setMinutes(d.getMinutes() > 30 ? 60 : d.getMinutes() > 0 ? 30 : 0, 0, 0);
  const last = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 23, 30);
  const soonest = new Date(now.getTime() + 60_000);
  const at = new Date(Math.max(Math.min(d.getTime(), last.getTime()), soonest.getTime()));
  return join(ymd(now), hm(at));
}

/** Puts a date and a time from two inputs back into one due value. */
export function withDate(date: string, current?: string | null): string | null {
  return date ? join(date, current ? timePart(current) : "") : null;
}
export function withTime(time: string, current?: string | null, now = new Date()): string {
  return join(current ? datePart(current) : ymd(now), time);
}
