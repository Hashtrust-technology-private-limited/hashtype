import { useEffect, useRef, useState } from "react";
import { hideWindow, inTauri, on } from "../lib/ipc";
import type { PillEvent, PillMode } from "../lib/types";

const LISTENING: Record<PillMode, string> = {
  dictate: "Listening",
  todo: "New todo",
  learning: "New learning",
};

/** The small pill shown at the bottom of the screen while a shortcut is held. */
export function Pill() {
  // In a browser preview there is no core to send events, so show the listening state.
  const [event, setEvent] = useState<PillEvent | null>(
    inTauri ? null : { mode: "dictate", state: "listening" },
  );
  const [seconds, setSeconds] = useState(0);
  const hideTimer = useRef<number | undefined>(undefined);

  useEffect(
    () =>
      on<PillEvent>("pill", (e) => {
        window.clearTimeout(hideTimer.current);
        if (e.state === "listening") setSeconds(0);
        setEvent(e);
        if (e.state === "released") {
          // Skeleton: there is no speech engine yet, so say so briefly and go away.
          hideTimer.current = window.setTimeout(() => {
            setEvent(null);
            hideWindow();
          }, 1400);
        }
      }),
    [],
  );

  useEffect(() => {
    if (event?.state !== "listening") return;
    const t = window.setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => window.clearInterval(t);
  }, [event]);

  if (!event) return null;
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

  return (
    <div className="ht-pillwrap">
      {event.state === "listening" ? (
        <div className="pill" role="status">
          <span className="dot rec" />
          <span className="wave" aria-hidden="true">
            <i /><i /><i /><i /><i />
          </span>
          {LISTENING[event.mode]}
          <time>{time}</time>
        </div>
      ) : (
        <div className="pill" role="status">
          Speech engine not connected yet
        </div>
      )}
    </div>
  );
}
