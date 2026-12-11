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
  /** Cloud cleanup: the larger model, or the smaller and quicker one. */
  cleanup: "accurate" | "fast";
  /** Local mode: an OpenAI-compatible address, Ollama's by default. */
  localCleanupUrl: string;
  /** Local mode: the cleanup model there. Empty means type the words as said. */
  localCleanupModel: string;
  reminderTime: string;
  morningSummary: boolean;
  reminderSound: boolean;
  quietInFocus: boolean;
  /** Look for new versions in the background and install them. */
  autoUpdate: boolean;
}

/** What Settings shows under Updates. */
export interface UpdateStatus {
  /** "off" means this build cannot update itself. */
  state: "off" | "idle" | "checking" | "current" | "available" | "installing" | "error";
  /** The version running now. */
  current: string;
  /** The new version, when there is one. */
  version?: string | null;
  error?: string | null;
  /** Installing asks for the computer's password (a .deb or .rpm install on Linux). */
  asksPassword: boolean;
}

/** The local speech model on this computer. */
export interface ModelStatus {
  state: "missing" | "downloading" | "ready";
  /** Bytes on disk, including a download that was stopped part way. */
  done: number;
  total: number;
  /** Why the last download stopped, if it failed. */
  error?: string | null;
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

/** A name or term spelled the person's way. */
export interface Term {
  id: string;
  word: string;
  /** Other spellings speech-to-text may produce for it. */
  heardAs: string[];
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
