export interface Shortcuts {
  dictate: string;
  todo: string;
  learning: string;
  openTodos: string;
}

export interface Settings {
  shortcuts: Shortcuts;
  cleanUpText: boolean;
  findTodos: boolean;
  sounds: boolean;
  soundSet: "soft" | "wood" | "glass";
  soundVolume: number;
  mode: "cloud" | "local";
  speechModel: string;
  cleanupModel: string;
  reminderTime: string;
  morningSummary: boolean;
  reminderSound: boolean;
}

export type Quadrant = 1 | 2 | 3 | 4;

export interface Todo {
  id: string;
  text: string;
  quadrant: Quadrant;
  done: boolean;
  /** Local "YYYY-MM-DD" or "YYYY-MM-DDTHH:MM". */
  due?: string | null;
  /** As stored: "daily", "weekdays", "weekly:mon", "monthly:15" or "every:3". When setting it, a bare
   *  "weekly" or "monthly" is also accepted; the core fills in the day from the due date. */
  repeat?: string | null;
  createdAt: number;
  doneAt?: number | null;
}

export interface Learning {
  id: string;
  text: string;
  enabled: boolean;
  createdAt: number;
}

export type PillMode = "dictate" | "todo" | "learning";
export interface PillEvent {
  mode: PillMode;
  state: "listening" | "working" | "done" | "error";
  /** Short text for "done" and "error". Empty means just disappear. */
  message: string;
}

export interface HistoryItem {
  id: string;
  at: number;
  mode: PillMode;
  raw: string;
  text: string;
}

export const QUADRANTS: { n: Quadrant; name: string }[] = [
  { n: 1, name: "Do" },
  { n: 2, name: "Schedule" },
  { n: 3, name: "Delegate" },
  { n: 4, name: "Limit" },
];
