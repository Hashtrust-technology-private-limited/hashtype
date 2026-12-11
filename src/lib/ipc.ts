// One place for every call into the Rust core. When the UI is opened in a plain browser
// (pnpm dev without Tauri) it falls back to sample data in memory, so screens can be
// worked on without building the desktop app.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { HistoryItem, Learning, ModelStatus, Quadrant, Settings, Term, Todo, UpdateStatus } from "./types";

export const inTauri = "__TAURI_INTERNALS__" in window;

export type WindowName = "settings" | "todos" | "pill";

export function windowName(): WindowName {
  if (inTauri) return getCurrentWindow().label as WindowName;
  const w = new URLSearchParams(location.search).get("w");
  return w === "todos" || w === "pill" ? w : "settings";
}

export function hideWindow() {
  if (inTauri) void getCurrentWindow().hide();
}

/** Calls `fn` when the window gains or loses focus. Returns a function that stops listening. */
export function onFocusChange(fn: (focused: boolean) => void): () => void {
  if (!inTauri) return () => {};
  const p = getCurrentWindow().onFocusChanged(({ payload }) => fn(payload));
  return () => void p.then((off) => off());
}

/** Subscribes to an event from the core. Returns a function that stops listening. */
export function on<T>(event: string, fn: (payload: T) => void): () => void {
  if (!inTauri) {
    const h = (e: Event) => fn((e as CustomEvent<T>).detail);
    window.addEventListener(`ht:${event}`, h);
    return () => window.removeEventListener(`ht:${event}`, h);
  }
  const p = listen<T>(event, (e) => fn(e.payload));
  return () => void p.then((off) => off());
}

// ---- sample data for the browser ----

const now = () => Math.floor(Date.now() / 1000);
const id = () => Math.random().toString(36).slice(2);
const mock = {
  settings: {
    shortcuts: { dictate: "Alt+Shift+D", todo: "Alt+Shift+T", learning: "Alt+Shift+L", openTodos: "Alt+Shift+Q" },
    cleanUpText: true,
    findTodos: true,
    sounds: true,
    soundSet: "soft",
    soundVolume: 0.6,
    mode: "cloud",
    speechModel: "whisper-large-v3-turbo",
    cleanup: "accurate",
    localCleanupUrl: "http://localhost:11434/v1",
    localCleanupModel: "",
    reminderTime: "09:00",
    morningSummary: true,
    reminderSound: true,
    quietInFocus: true,
    autoUpdate: true,
  } as Settings,
  todos: [
    { id: id(), text: "Call the bank about the GST refund", quadrant: 1, done: false, due: "2026-01-05", createdAt: now() },
    {
      id: id(),
      text: "Send proposal to the freight client",
      quadrant: 1,
      done: false,
      due: `${new Date().toLocaleDateString("en-CA")}T23:30`,
      createdAt: now(),
    },
    {
      id: id(),
      text: "Send the weekly report",
      quadrant: 2,
      done: false,
      due: "2099-01-05",
      repeat: "weekly:mon",
      createdAt: now(),
    },
    { id: id(), text: "Reply to vendor emails", quadrant: 3, done: false, createdAt: now() },
    { id: id(), text: "Try the new terminal theme", quadrant: 4, done: false, createdAt: now() },
  ] as Todo[],
  learnings: [
    { id: id(), text: "Never use exclamation marks.", enabled: true, createdAt: now() },
    { id: id(), text: "Use British spelling.", enabled: false, createdAt: now() },
  ] as Learning[],
  terms: [
    { id: id(), word: "Hashtrust", heardAs: ["hash trust", "hashtrusts"], createdAt: now() },
    { id: id(), word: "Parakeet", heardAs: [], createdAt: now() },
  ] as Term[],
};
const mockHistory: HistoryItem[] = [
  {
    id: id(),
    at: now() - 120,
    mode: "dictate",
    raw: "um so lets meet on thursday no friday at three",
    text: "Let's meet on Friday at three.",
  },
];
let mockKey = false;
const announce = (event: string) => window.dispatchEvent(new CustomEvent(`ht:${event}`));

function call<T>(cmd: string, args: Record<string, unknown>, fallback: () => T): Promise<T> {
  return inTauri ? invoke<T>(cmd, args) : Promise.resolve().then(fallback);
}

// ---- settings ----

export const getSettings = () => call("get_settings", {}, () => structuredClone(mock.settings));

export const setSettings = (settings: Settings) =>
  call<void>("set_settings", { settings }, () => {
    mock.settings = structuredClone(settings);
    announce("settings-changed");
  });

// ---- updates ----

// In the browser, pretend a new version is waiting so the row can be worked on.
const mockUpdate: UpdateStatus = { state: "idle", current: "0.1.0", asksPassword: false };

export const updateStatus = () => call<UpdateStatus>("update_status", {}, () => ({ ...mockUpdate }));

export const checkForUpdate = () =>
  call<UpdateStatus>("check_for_update", {}, () => ({ ...mockUpdate, state: "available", version: "0.2.0" }));

/** Installs the new version and restarts. Comes back if nothing is newer, or if that failed. */
export const installUpdate = () => call<void>("install_update", {}, () => {});

export const shortcutProblems = () => call<string[]>("shortcut_problems", {}, () => []);

// ---- todos ----

export const listTodos = () => call("list_todos", {}, () => structuredClone(mock.todos));

export const addTodo = (text: string, quadrant?: Quadrant, due?: string | null, repeat?: string | null) =>
  call<Todo>("add_todo", { text, quadrant, due, repeat }, () => {
    const todo: Todo = { id: id(), text: text.trim(), quadrant: quadrant ?? 2, done: false, due, repeat, createdAt: now() };
    mock.todos.push(todo);
    announce("todos-changed");
    return todo;
  });

export type TodoPatch = Partial<Pick<Todo, "text" | "quadrant" | "done" | "due" | "repeat">>;

export const updateTodo = (todoId: string, patch: TodoPatch) =>
  call<void>("update_todo", { id: todoId, patch }, () => {
    const t = mock.todos.find((x) => x.id === todoId);
    if (t) Object.assign(t, patch);
    if (t && patch.done !== undefined) t.doneAt = patch.done ? now() : null;
    announce("todos-changed");
  });

/** Skips this round of a repeating todo: it moves to its next date. */
export const skipTodo = (todoId: string) =>
  call<void>("skip_todo", { id: todoId }, () => {
    // Sample data only: a rough next date. The real rules are in the core's schedule.rs.
    const t = mock.todos.find((x) => x.id === todoId);
    if (t?.due && t.repeat) {
      const days = t.repeat.startsWith("weekly") ? 7 : t.repeat.startsWith("monthly") ? 30 : 1;
      const d = new Date(`${t.due.slice(0, 10)}T12:00`);
      d.setDate(d.getDate() + days);
      t.due = d.toLocaleDateString("en-CA") + t.due.slice(10);
    }
    announce("todos-changed");
  });

export const deleteTodo = (todoId: string) =>
  call<void>("delete_todo", { id: todoId }, () => {
    mock.todos = mock.todos.filter((x) => x.id !== todoId);
    announce("todos-changed");
  });

/** Saves todos and learnings to the Downloads folder. Returns the file's name. */
export const exportData = (format: "md" | "csv") =>
  call<string>("export_data", { format }, () => `hashtype-export-sample.${format}`);

export const openSettings = () => call<void>("open_settings", {}, () => {});

// ---- learnings ----

export const listLearnings = () => call("list_learnings", {}, () => structuredClone(mock.learnings));

export const addLearning = (text: string) =>
  call<Learning>("add_learning", { text }, () => {
    const l: Learning = { id: id(), text: text.trim(), enabled: true, createdAt: now() };
    mock.learnings.push(l);
    announce("learnings-changed");
    return l;
  });

export const updateLearning = (learningId: string, patch: { text?: string; enabled?: boolean }) =>
  call<void>("update_learning", { id: learningId, ...patch }, () => {
    const l = mock.learnings.find((x) => x.id === learningId);
    if (l) Object.assign(l, patch);
    announce("learnings-changed");
  });

export const deleteLearning = (learningId: string) =>
  call<void>("delete_learning", { id: learningId }, () => {
    mock.learnings = mock.learnings.filter((x) => x.id !== learningId);
    announce("learnings-changed");
  });

// ---- Groq API key (kept in the system keychain, never returned to the UI) ----

export const hasApiKey = () => call<boolean>("has_api_key", {}, () => mockKey);
export const setApiKey = (key: string) =>
  call<void>("set_api_key", { key }, () => {
    mockKey = true;
  });
export const deleteApiKey = () =>
  call<void>("delete_api_key", {}, () => {
    mockKey = false;
  });

// ---- dictionary ----

export const listTerms = () => call("list_terms", {}, () => structuredClone(mock.terms));

/** `heardAs` is the "sounds like" box as typed: spellings separated by commas. */
export const addTerm = (word: string, heardAs: string) =>
  call<Term>("add_term", { word, heardAs }, () => {
    const clean = word.trim();
    if (mock.terms.some((t) => t.word.toLowerCase() === clean.toLowerCase())) throw `${clean} is already in the dictionary.`;
    const heard = heardAs
      .split(/[,;]/)
      .map((h) => h.trim())
      .filter(Boolean)
      // Like the core: drop a spelling that is the word itself, or a repeat.
      .filter(
        (h, i, all) =>
          h.toLowerCase() !== clean.toLowerCase() && all.findIndex((x) => x.toLowerCase() === h.toLowerCase()) === i,
      );
    const t: Term = { id: id(), word: clean, heardAs: heard, createdAt: now() };
    mock.terms.push(t);
    announce("terms-changed");
    return t;
  });

export const deleteTerm = (termId: string) =>
  call<void>("delete_term", { id: termId }, () => {
    mock.terms = mock.terms.filter((t) => t.id !== termId);
    announce("terms-changed");
  });

// ---- local mode ----

const TOTAL = 670_619_706;
const mockModel: ModelStatus = { state: "missing", done: 0, total: TOTAL };
let mockTimer: number | undefined;
const mockAnnounce = () => window.dispatchEvent(new CustomEvent("ht:model-status", { detail: { ...mockModel } }));

export const localModelStatus = () => call<ModelStatus>("local_model_status", {}, () => ({ ...mockModel }));
/** Progress arrives through the "model-status" event. */
export const downloadLocalModel = () =>
  call<void>("download_local_model", {}, () => {
    if (mockModel.state === "downloading") return;
    mockModel.state = "downloading";
    mockTimer = window.setInterval(() => {
      mockModel.done = Math.min(TOTAL, mockModel.done + 40_000_000);
      if (mockModel.done === TOTAL) {
        mockModel.state = "ready";
        window.clearInterval(mockTimer);
      }
      mockAnnounce();
    }, 200);
  });
export const cancelLocalModelDownload = () =>
  call<void>("cancel_local_model_download", {}, () => {
    window.clearInterval(mockTimer);
    mockModel.state = "missing";
    mockAnnounce();
  });
export const deleteLocalModel = () =>
  call<void>("delete_local_model", {}, () => {
    Object.assign(mockModel, { state: "missing", done: 0 });
    mockAnnounce();
  });
/** The models a local cleanup server offers. Fails when nothing answers at the address. */
export const localCleanupModels = (address: string) =>
  call<string[]>("local_cleanup_models", { address }, () => {
    if (new URLSearchParams(location.search).get("ollama") === "off") throw "Could not reach the local model. Is the server at that address running?";
    return ["gemma3:4b", "llama3.2:3b", "qwen3:4b"];
  });

/** Why a shortcut opened the settings window, if it did. Read once. */
export const takeNotice = () =>
  call<string | null>("take_notice", {}, () => new URLSearchParams(location.search).get("notice"));

// ---- history ----

export const listHistory = () => call("list_history", {}, () => structuredClone(mockHistory));
export const clearHistory = () =>
  call<void>("clear_history", {}, () => {
    mockHistory.length = 0;
    announce("history-changed");
  });

// ---- permissions (macOS) ----

export const accessibilityAllowed = () =>
  call<boolean>("accessibility_allowed", {}, () => new URLSearchParams(location.search).get("ax") !== "off");
export const openAccessibilitySettings = () => call<void>("open_accessibility_settings", {}, () => {});

// ---- sounds ----

/** Plays one sound so it can be heard in settings. */
export const playSound = (name: string, set?: string) => call<void>("play_sound", { name, set }, () => {});
