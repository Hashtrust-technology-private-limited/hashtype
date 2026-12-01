import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as due from "../lib/due";
import * as ipc from "../lib/ipc";
import { QUADRANTS, type Quadrant, type Todo } from "../lib/types";

const startOfToday = () => new Date().setHours(0, 0, 0, 0) / 1000;

type MenuView = "main" | "due" | "repeat" | "snooze" | "delete";
interface Menu {
  id: string;
  x: number;
  y: number;
  view: MenuView;
  /** The due value as last set from this menu, ahead of the list catching up. */
  due?: string | null;
}
const MENU_W = 236;
const MENU_H = 330;

/** Keeps the menu inside the window. */
const place = (x: number, y: number) => ({
  x: Math.max(8, Math.min(x, window.innerWidth - MENU_W - 8)),
  y: Math.max(8, Math.min(y, window.innerHeight - MENU_H - 8)),
});

/** The four-quadrant panel that opens from the menu bar icon or the Open todos shortcut. */
export function Todos() {
  const [todos, setTodos] = useState<Todo[]>([]);
  const [draft, setDraft] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [over, setOver] = useState<Quadrant | null>(null);
  const [undo, setUndo] = useState<Todo | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const [now, setNow] = useState(() => new Date());
  // null means the search box is closed.
  const [query, setQuery] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const [notice, setNotice] = useState("");
  const undoTimer = useRef<number | undefined>(undefined);
  const noticeTimer = useRef<number | undefined>(undefined);

  const refresh = useCallback(() => void ipc.listTodos().then(setTodos), []);
  useEffect(() => {
    refresh();
    return ipc.on("todos-changed", refresh);
  }, [refresh]);

  // "Today" and "Overdue" change as the clock moves, with no change to the list.
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  // Open todos, plus the ones ticked off today so a slip can be un-ticked.
  const visible = useMemo(() => {
    const today = startOfToday();
    return todos.filter((t) => !t.done || (t.doneAt ?? 0) >= today);
  }, [todos]);
  const open = visible.filter((t) => !t.done);
  const doneToday = visible.length - open.length;
  // Search looks through every todo, including ones done on earlier days. Open ones first.
  const words = (query ?? "").toLowerCase().split(/\s+/).filter(Boolean);
  const searching = words.length > 0;
  const found = useMemo(() => {
    if (words.length === 0) return [];
    const hits = todos.filter((t) => words.every((w) => t.text.toLowerCase().includes(w)));
    return [...hits.filter((t) => !t.done), ...hits.filter((t) => t.done)];
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [todos, query]);
  /** The todos on screen, in the order the arrow keys walk them. */
  const shown = useMemo(
    () => (searching ? found : QUADRANTS.flatMap((q) => visible.filter((t) => t.quadrant === q.n))),
    [searching, found, visible],
  );
  const menuTodo = menu ? todos.find((t) => t.id === menu.id) : undefined;

  const remove = useCallback((todo: Todo) => {
    void ipc.deleteTodo(todo.id);
    setUndo(todo);
    window.clearTimeout(undoTimer.current);
    undoTimer.current = window.setTimeout(() => setUndo(null), 6000);
  }, []);

  /** A repeating todo asks first: this round only, or every round to come. */
  const askRemove = useCallback(
    (todo: Todo, at?: { x: number; y: number }) => {
      if (todo.repeat && !todo.done) {
        setMenu({ id: todo.id, ...place(at?.x ?? 200, at?.y ?? 160), view: "delete" });
      } else {
        remove(todo);
      }
    },
    [remove],
  );

  const restore = () => {
    if (!undo) return;
    void ipc.addTodo(undo.text, undo.quadrant, undo.due, undo.repeat);
    setUndo(null);
  };

  const saveEdit = () => {
    if (editing?.text.trim()) void ipc.updateTodo(editing.id, { text: editing.text });
    setEditing(null);
  };

  // Keyboard: arrows select, 1 to 4 move, Space ticks, Delete removes, Esc closes.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (menu) return setMenu(null);
        if (exporting) return setExporting(false);
        if (editing) return setEditing(null);
        if (query !== null) return setQuery(null);
        return ipc.hideWindow();
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        return setQuery((q) => q ?? "");
      }
      if (e.target instanceof HTMLInputElement || menu) return;
      const order = shown;
      const i = order.findIndex((t) => t.id === selected);
      const current = order[i];
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const next = e.key === "ArrowDown" ? Math.min(i + 1, order.length - 1) : Math.max(i - 1, 0);
        if (order[next]) setSelected(order[next].id);
      } else if (!current) {
        return;
      } else if (["1", "2", "3", "4"].includes(e.key)) {
        void ipc.updateTodo(current.id, { quadrant: Number(e.key) as Quadrant });
      } else if (e.key === " ") {
        e.preventDefault();
        void ipc.updateTodo(current.id, { done: !current.done });
      } else if (e.key === "Enter") {
        setEditing({ id: current.id, text: current.text });
      } else if (e.key === "Delete" || e.key === "Backspace") {
        askRemove(current);
        if (!current.repeat) setSelected(order[i + 1]?.id ?? order[i - 1]?.id ?? null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [shown, selected, askRemove, menu, editing, query, exporting]);

  // Clicking away closes the panel, like any menu bar popover.
  useEffect(
    () =>
      ipc.onFocusChange((focused) => {
        if (focused) return;
        setMenu(null);
        setExporting(false);
        ipc.hideWindow();
      }),
    [],
  );

  const add = () => {
    if (!draft.trim()) return;
    void ipc.addTodo(draft);
    setDraft("");
  };

  const openMenu = (e: React.MouseEvent, t: Todo) => {
    e.preventDefault();
    setSelected(t.id);
    setMenu({ id: t.id, ...place(e.clientX, e.clientY), view: "main", due: t.due });
  };

  /** Applies a change from the menu and closes it. */
  const set = (patch: ipc.TodoPatch) => {
    if (menu) void ipc.updateTodo(menu.id, patch);
    setMenu(null);
  };
  const go = (view: MenuView) => setMenu((m) => m && { ...m, view });
  /** The date and time boxes each change one half of the due value. Both work from the
   *  value kept in the menu, so a quick second change builds on the first. */
  const setDue = (next: string | null) => {
    if (!menu) return;
    setMenu({ ...menu, due: next });
    void ipc.updateTodo(menu.id, { due: next });
  };
  const menuDue = menu?.due;

  const runExport = (format: "md" | "csv") => {
    setExporting(false);
    // The message stays for a while from when it appears, and a newer one replaces it.
    const say = (text: string) => {
      setNotice(text);
      window.clearTimeout(noticeTimer.current);
      noticeTimer.current = window.setTimeout(() => setNotice(""), 8000);
    };
    ipc
      .exportData(format)
      .then((name) => say(`Saved to Downloads as ${name}`))
      .catch((e) => say(String(e)));
  };

  const row = (t: Todo, withQuadrant = false) => {
    const late = !t.done && !!t.due && due.isOverdue(t.due, now);
    return (
      <div
        key={t.id}
        className={`ht-todo${t.done ? " done" : ""}${selected === t.id ? " sel" : ""}`}
        draggable={editing?.id !== t.id && !withQuadrant}
        onDragStart={(e) => e.dataTransfer.setData("text/plain", t.id)}
        onClick={() => setSelected(t.id)}
        onDoubleClick={() => setEditing({ id: t.id, text: t.text })}
        onContextMenu={(e) => openMenu(e, t)}
      >
        <button
          className="cbox"
          role="checkbox"
          aria-checked={t.done}
          aria-label={t.done ? "Mark as not done" : "Mark as done"}
          onClick={() => void ipc.updateTodo(t.id, { done: !t.done })}
        />
        {withQuadrant && (
          <span className={`ht-num q${t.quadrant}`} title={QUADRANTS[t.quadrant - 1].name}>
            {t.quadrant}
          </span>
        )}
        {editing?.id === t.id ? (
          <input
            className="field ht-edit"
            value={editing.text}
            autoFocus
            aria-label="Todo text"
            onChange={(e) => setEditing({ id: t.id, text: e.target.value })}
            onKeyDown={(e) => e.key === "Enter" && saveEdit()}
            onBlur={saveEdit}
          />
        ) : (
          <span>{t.text}</span>
        )}
        {!t.done && t.due && (
          <span
            className={`tag ${late ? "o" : "s"}`}
            title={`Due ${due.dueLabel(t.due, now)}${t.repeat ? `. ${due.repeatLabel(t.repeat)}` : ""}`}
          >
            {t.repeat && <span aria-label={due.repeatLabel(t.repeat)}>↻</span>}
            {late ? "Overdue" : due.dueLabel(t.due, now)}
          </span>
        )}
        <button className="ht-x" aria-label="Delete todo" onClick={(e) => askRemove(t, { x: e.clientX - MENU_W, y: e.clientY })}>
          ✕
        </button>
      </div>
    );
  };

  return (
    <div className="ht-panel">
      <div className="ht-ph">
        <b>Todos</b>
        <span>
          {open.length} open ·{" "}
          <button className="ht-link" onClick={() => setQuery(query === null ? "" : null)}>
            {query === null ? "Search" : "Close search"}
          </button>
        </span>
      </div>
      <div className="ht-addrow">
        <input
          className="field"
          placeholder="Type a todo and press Enter"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          autoFocus
          aria-label="New todo"
        />
      </div>
      {query !== null && (
        <div className="ht-addrow">
          <input
            className="field"
            type="search"
            placeholder="Search open and done todos"
            value={query}
            autoFocus
            onChange={(e) => setQuery(e.target.value)}
            aria-label="Search todos"
          />
        </div>
      )}
      {searching && (
        <div className="ht-results" aria-label="Search results" aria-live="polite">
          <p className="ht-none">
            {found.length === 0 ? "No todo matches that." : `${found.length} found, open ones first.`}
          </p>
          {found.map((t) => row(t, true))}
        </div>
      )}
      <div className="ht-axis" hidden={searching}>
        <span>Urgent</span>
        <span>Not urgent</span>
      </div>
      <div className="ht-quad" hidden={searching}>
        {QUADRANTS.map((q) => {
          const items = visible.filter((t) => t.quadrant === q.n);
          return (
            <section
              key={q.n}
              className={`ht-q${over === q.n ? " over" : ""}`}
              aria-label={q.name}
              onDragOver={(e) => {
                e.preventDefault();
                setOver(q.n);
              }}
              onDragLeave={() => setOver((o) => (o === q.n ? null : o))}
              onDrop={(e) => {
                e.preventDefault();
                setOver(null);
                const id = e.dataTransfer.getData("text/plain");
                if (id) void ipc.updateTodo(id, { quadrant: q.n });
              }}
            >
              <div className="ht-qh">
                <span className={`ht-num q${q.n}`}>{q.n}</span>
                {q.name}
                <span>{items.filter((t) => !t.done).length}</span>
              </div>
              {items.length === 0 && <p className="ht-none">Nothing here.</p>}
              {items.map((t) => row(t))}
            </section>
          );
        })}
      </div>
      <div className="ht-pf">
        {undo ? (
          <span>
            Todo deleted.{" "}
            <button className="ht-link" onClick={restore}>
              Undo
            </button>
          </span>
        ) : (
          <span>{notice || "Right-click a todo for its date, repeat and snooze."}</span>
        )}
        <span>
          <b>Done today {doneToday}</b> ·{" "}
          <button className="ht-link" aria-haspopup="menu" aria-expanded={exporting} onClick={() => setExporting(!exporting)}>
            Export
          </button>{" "}
          ·{" "}
          <button className="ht-link" onClick={() => void ipc.openSettings()}>
            Settings
          </button>
        </span>
      </div>

      {exporting && (
        <>
          <div className="ht-shade" onClick={() => setExporting(false)} />
          <div className="ht-menu ht-export" role="menu">
            <p>Export todos, learnings and dictionary</p>
            <button role="menuitem" onClick={() => runExport("md")}>
              Markdown
              <small>Reads like a list</small>
            </button>
            <button role="menuitem" onClick={() => runExport("csv")}>
              CSV
              <small>Opens in a spreadsheet</small>
            </button>
          </div>
        </>
      )}

      {menu && menuTodo && (
        <>
          <div className="ht-shade" onClick={() => setMenu(null)} onContextMenu={(e) => (e.preventDefault(), setMenu(null))} />
          <div className="ht-menu" role="menu" style={{ left: Math.max(8, menu.x), top: menu.y, width: MENU_W }}>
            {menu.view === "main" && (
              <>
                {QUADRANTS.map((q) => (
                  <button
                    key={q.n}
                    role="menuitem"
                    className={menuTodo.quadrant === q.n ? "on" : ""}
                    onClick={() => set({ quadrant: q.n })}
                  >
                    Move to {q.name}
                    <span className="key">{q.n}</span>
                  </button>
                ))}
                <hr />
                <button role="menuitem" onClick={() => go("due")}>
                  Set due date
                  <small>{menuTodo.due ? due.dueLabel(menuTodo.due, now) : "None"}</small>
                </button>
                <button role="menuitem" onClick={() => go("repeat")}>
                  Repeat
                  <small>{menuTodo.repeat ? due.repeatLabel(menuTodo.repeat) : "Never"}</small>
                </button>
                <button role="menuitem" onClick={() => go("snooze")}>
                  Snooze
                  <small>Remind me later</small>
                </button>
                <button
                  role="menuitem"
                  onClick={() => {
                    setEditing({ id: menuTodo.id, text: menuTodo.text });
                    setMenu(null);
                  }}
                >
                  Edit
                  <small>Double-click</small>
                </button>
                <button
                  role="menuitem"
                  onClick={() => {
                    if (menuTodo.repeat && !menuTodo.done) return go("delete");
                    remove(menuTodo);
                    setMenu(null);
                  }}
                >
                  Delete
                  <span className="key">⌫</span>
                </button>
              </>
            )}
            {menu.view === "due" && (
              <>
                <p>Due date</p>
                <button role="menuitem" onClick={() => set({ due: due.dayFromNow(0, menuTodo.due) })}>
                  Today
                </button>
                <button role="menuitem" onClick={() => set({ due: due.dayFromNow(1, menuTodo.due) })}>
                  Tomorrow
                </button>
                <button role="menuitem" onClick={() => set({ due: due.dayFromNow(7, menuTodo.due) })}>
                  Next week
                </button>
                <div className="ht-when">
                  <input
                    className="field"
                    type="date"
                    aria-label="Due date"
                    value={menuDue ? due.datePart(menuDue) : ""}
                    onChange={(e) => setDue(due.withDate(e.target.value, menuDue))}
                  />
                  <input
                    className="field"
                    type="time"
                    aria-label="Due time"
                    value={menuDue ? due.timePart(menuDue) : ""}
                    onChange={(e) => setDue(due.withTime(e.target.value, menuDue))}
                  />
                </div>
                <hr />
                <button role="menuitem" onClick={() => set({ due: null, repeat: null })}>
                  No due date
                  {menuTodo.repeat && <small>Stops repeating</small>}
                </button>
              </>
            )}
            {menu.view === "repeat" && (
              <>
                <p>Repeat</p>
                {due.REPEAT_CHOICES.map((c) => {
                  const kind = menuTodo.repeat?.split(":")[0] ?? null;
                  return (
                    <button
                      key={c.name}
                      role="menuitem"
                      className={kind === c.rule ? "on" : ""}
                      onClick={() => set({ repeat: c.rule })}
                    >
                      {c.rule ? c.name : menuTodo.repeat ? "Stop repeating" : c.name}
                    </button>
                  );
                })}
                {menuTodo.repeat?.startsWith("every") && <p>{due.repeatLabel(menuTodo.repeat)}, set by voice.</p>}
              </>
            )}
            {menu.view === "snooze" && (
              <>
                <p>Remind me</p>
                <button role="menuitem" onClick={() => set({ due: due.laterToday() })}>
                  Later today
                  <small>{due.dueLabel(due.laterToday(now), now).replace("Today ", "")}</small>
                </button>
                <button role="menuitem" onClick={() => set({ due: due.dayFromNow(1, menuTodo.due) })}>
                  Tomorrow
                </button>
                <button role="menuitem" onClick={() => set({ due: due.dayFromNow(7, menuTodo.due) })}>
                  Next week
                </button>
              </>
            )}
            {menu.view === "delete" && (
              <>
                <p>This todo repeats</p>
                <button
                  role="menuitem"
                  onClick={() => {
                    void ipc.skipTodo(menuTodo.id);
                    setMenu(null);
                  }}
                >
                  Skip this one
                  <small>Keeps repeating</small>
                </button>
                <button
                  role="menuitem"
                  onClick={() => {
                    remove(menuTodo);
                    setMenu(null);
                  }}
                >
                  Delete all future ones
                </button>
              </>
            )}
          </div>
        </>
      )}
    </div>
  );
}
