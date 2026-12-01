import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as ipc from "../lib/ipc";
import { QUADRANTS, type Quadrant, type Todo } from "../lib/types";

const startOfToday = () => new Date().setHours(0, 0, 0, 0) / 1000;

/** The four-quadrant panel that opens from the menu bar icon or the Open todos shortcut. */
export function Todos() {
  const [todos, setTodos] = useState<Todo[]>([]);
  const [draft, setDraft] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [over, setOver] = useState<Quadrant | null>(null);
  const [undo, setUndo] = useState<Todo | null>(null);
  const undoTimer = useRef<number | undefined>(undefined);

  const refresh = useCallback(() => void ipc.listTodos().then(setTodos), []);
  useEffect(() => {
    refresh();
    return ipc.on("todos-changed", refresh);
  }, [refresh]);

  // Open todos, plus the ones ticked off today so a slip can be un-ticked.
  const visible = useMemo(() => {
    const today = startOfToday();
    return todos.filter((t) => !t.done || (t.doneAt ?? 0) >= today);
  }, [todos]);
  const open = visible.filter((t) => !t.done);
  const doneToday = visible.length - open.length;

  const remove = useCallback((todo: Todo) => {
    void ipc.deleteTodo(todo.id);
    setUndo(todo);
    window.clearTimeout(undoTimer.current);
    undoTimer.current = window.setTimeout(() => setUndo(null), 6000);
  }, []);

  const restore = () => {
    if (!undo) return;
    void ipc.addTodo(undo.text, undo.quadrant);
    setUndo(null);
  };

  // Keyboard: arrows select, 1 to 4 move, Space ticks, Delete removes, Esc closes.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") return ipc.hideWindow();
      if (e.target instanceof HTMLInputElement) return;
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
      } else if (e.key === "Delete" || e.key === "Backspace") {
        remove(current);
        setSelected(order[i + 1]?.id ?? order[i - 1]?.id ?? null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [visible, selected, remove]);

  // Clicking away closes the panel, like any menu bar popover.
  useEffect(() => ipc.onFocusChange((focused) => !focused && ipc.hideWindow()), []);

  const add = () => {
    if (!draft.trim()) return;
    void ipc.addTodo(draft);
    setDraft("");
  };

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
              {items.map((t) => (
                <div
                  key={t.id}
                  className={`ht-todo${t.done ? " done" : ""}${selected === t.id ? " sel" : ""}`}
                  draggable
                  onDragStart={(e) => e.dataTransfer.setData("text/plain", t.id)}
                  onClick={() => setSelected(t.id)}
                >
                  <button
                    className="cbox"
                    role="checkbox"
                    aria-checked={t.done}
                    aria-label={t.done ? "Mark as not done" : "Mark as done"}
                    onClick={() => void ipc.updateTodo(t.id, { done: !t.done })}
                  />
                  <span>{t.text}</span>
                  <button className="ht-x" aria-label="Delete todo" onClick={() => remove(t)}>
                    ✕
                  </button>
                </div>
              ))}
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
          <span>Top row: important. Bottom row: not important.</span>
        )}
        <span>
          <b>Done today {doneToday}</b>
        </span>
      </div>
    </div>
  );
}
