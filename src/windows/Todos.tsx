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
  const undoTimer = useRef<number | undefined>(undefined);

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
        if (editing) return setEditing(null);
        return ipc.hideWindow();
      }
      if (e.target instanceof HTMLInputElement || menu) return;
      const order = QUADRANTS.flatMap((q) => visible.filter((t) => t.quadrant === q.n));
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
  }, [visible, selected, askRemove, menu, editing]);

  // Clicking away closes the panel, like any menu bar popover.
  useEffect(
    () =>
      ipc.onFocusChange((focused) => {
        if (focused) return;
        setMenu(null);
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

  return (
    <div className="ht-panel">
      <div className="ht-ph">
        <b>Todos</b>
        <span>{open.length} open</span>
      </div>
      <div className="ht-addrow">
        <input
          className="field"
          placeholder="Type a todo and press Enter"
          value={draft}
          autoFocus
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          aria-label="New todo"
        />
      </div>
      <div className="ht-axis">
        <span>Urgent</span>
        <span>Not urgent</span>
      </div>
      <div className="ht-quad">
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
              {items.map((t) => {
                const late = !t.done && !!t.due && due.isOverdue(t.due, now);
                return (
                  <div
                    key={t.id}
                    className={`ht-todo${t.done ? " done" : ""}${selected === t.id ? " sel" : ""}`}
                    draggable={editing?.id !== t.id}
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
                    <button
                      className="ht-x"
                      aria-label="Delete todo"
                      onClick={(e) => askRemove(t, { x: e.clientX - MENU_W, y: e.clientY })}
                    >
                      ✕
                    </button>
                  </div>
                );
              })}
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
          <span>Right-click a todo for its date, repeat and snooze.</span>
        )}
        <span>
          <b>Done today {doneToday}</b>
        </span>
      </div>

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
                <button role="menuitem" onClick={() => set({ due: due.laterToday(now) })}>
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
