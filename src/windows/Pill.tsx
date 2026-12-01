import { useEffect, useRef, useState } from "react";
import { hideWindow, inTauri, on } from "../lib/ipc";
import type { PillEvent, PillMode } from "../lib/types";

const LISTENING: Record<PillMode, string> = {
  dictate: "Listening",
  todo: "New todo",
  learning: "New learning",
};
const WORKING: Record<PillMode, string> = {
  dictate: "Cleaning up",
  todo: "Saving todo",
  learning: "Saving learning",
};

/** The small pill shown at the bottom of the screen while Hashtype listens and works. */
export function Pill() {
  // In a browser preview there is no core to send events, so show the listening state.
  const [event, setEvent] = useState<PillEvent | null>(
    inTauri ? null : { mode: "dictate", state: "listening", message: "" },
  );
  const [seconds, setSeconds] = useState(0);
  const hideTimer = useRef<number | undefined>(undefined);

  useEffect(
    () =>
      on<PillEvent>("pill", (e) => {
        window.clearTimeout(hideTimer.current);
        if (e.state === "listening") setSeconds(0);
        setEvent(e);
        if (e.state === "done" || e.state === "error") {
          // Results stay just long enough to read. Errors stay a little longer.
          const stay = !e.message ? 0 : e.state === "error" ? 3200 : 1200;
          hideTimer.current = window.setTimeout(() => {
            setEvent(null);
            hideWindow();
          }, stay);
        }
      }),
    [],
  );

  useEffect(() => {
    if (event?.state !== "listening") return;
    const t = window.setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => window.clearInterval(t);
  }, [event]);

  if (!event || ((event.state === "done" || event.state === "error") && !event.message)) return null;
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

  return (
    <div className="ht-pillwrap">
      {event.state === "listening" && (
        <div className="pill" role="status">
          <span className="dot rec" />
          <span className="wave" aria-hidden="true">
            <i /><i /><i /><i /><i />
          </span>
          {LISTENING[event.mode]}
          <time>{time}</time>
        </div>
      )}
      {event.state === "working" && (
        <div className="pill" role="status">
          <span className="spin" aria-hidden="true" />
          {WORKING[event.mode]}
        </div>
      )}
      {event.state === "done" && (
        <div className="pill" role="status">
          <span className="dot" />
          {event.message}
        </div>
      )}
      {event.state === "error" && (
        <div className="pill msg" role="alert">
          {event.message}
        </div>
      )}
    </div>
  );
}
