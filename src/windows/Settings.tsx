import { useCallback, useEffect, useRef, useState } from "react";
import * as ipc from "../lib/ipc";
import { Mark } from "../lib/Mark";
import type { HistoryItem, Learning, Settings as SettingsData, Shortcuts } from "../lib/types";

type Page = "General" | "AI models" | "Learnings" | "History";
const PAGES: Page[] = ["General", "AI models", "Learnings", "History"];

function Switch({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button className="switch" role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)} />
  );
}

function Row({ title, hint, children }: { title: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="ht-set">
      <div>
        {title}
        {hint && <small>{hint}</small>}
      </div>
      {children}
    </div>
  );
}

export function Settings() {
  const [page, setPage] = useState<Page>("General");
  const [settings, setSettings] = useState<SettingsData | null>(null);

  useEffect(() => {
    void ipc.getSettings().then(setSettings);
  }, []);

  const save = useCallback((next: SettingsData) => {
    setSettings(next);
    return ipc.setSettings(next);
  }, []);

  // Whether a Groq key is saved. Dictation in cloud mode cannot work without one.
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  // True when a shortcut opened this window because the key is missing.
  const [askedForKey, setAskedForKey] = useState(false);
  const refreshKey = useCallback(() => void ipc.hasApiKey().then(setHasKey), []);
  // macOS only: whether Hashtype may watch for the talk key and paste. True elsewhere.
  const [mayType, setMayType] = useState(true);

  useEffect(() => {
    const check = () => {
      refreshKey();
      void ipc.accessibilityAllowed().then(setMayType);
      void ipc.takeNotice().then((notice) => {
        if (notice === "missing-key") {
          setPage("AI models");
          setAskedForKey(true);
        }
      });
    };
    check();
    const offNotice = ipc.on("notice", check);
    const offFocus = ipc.onFocusChange((focused) => focused && check());
    return () => {
      offNotice();
      offFocus();
    };
  }, [refreshKey]);

  if (!settings) return null;
  const needsKey = settings.mode === "cloud" && hasKey === false;

  return (
    <div className="ht-body">
      <nav className="ht-side" aria-label="Settings sections">
        <div className="ht-brand">
          <Mark /> hashtype
        </div>
        {PAGES.map((p) => (
          <button key={p} className={p === page ? "on" : ""} onClick={() => setPage(p)}>
            {p}
          </button>
        ))}
      </nav>
      <main className="ht-main">
        {!mayType && (
          <div className="ht-banner" role="alert">
            <div>
              <b>Allow Hashtype under Accessibility.</b>
              <span>
                macOS needs this before Hashtype can notice the talk key and type for you. Switch Hashtype on
                in the list. If it is already on, remove it with the minus button and add it again.
              </span>
            </div>
            <button className="btn dk compact" onClick={() => void ipc.openAccessibilitySettings()}>
              Open settings
            </button>
          </div>
        )}
        {needsKey && page !== "AI models" && (
          <div className="ht-banner" role="status">
            <div>
              <b>One step left: add your Groq API key.</b>
              <span>Dictation will not work until a key is saved.</span>
            </div>
            <button className="btn dk compact" onClick={() => setPage("AI models")}>
              Add key
            </button>
          </div>
        )}
        {page === "General" && <General settings={settings} save={save} />}
        {page === "AI models" && (
          <Models
            settings={settings}
            save={save}
            hasKey={hasKey}
            askedForKey={askedForKey && needsKey}
            onKeyChange={(saved) => {
              setHasKey(saved);
              if (saved) setAskedForKey(false);
            }}
          />
        )}
        {page === "Learnings" && <Learnings />}
        {page === "History" && <History />}
      </main>
    </div>
  );
}

type PageProps = { settings: SettingsData; save: (s: SettingsData) => Promise<void> };

const SHORTCUT_ROWS: { key: keyof Shortcuts; title: string; hint: string }[] = [
  { key: "dictate", title: "Dictate", hint: "Hold to talk. Types clean text at your cursor" },
  { key: "todo", title: "Add a todo", hint: "Hold to talk. Saves a task to the four quadrants" },
  { key: "learning", title: "Teach a learning", hint: "Hold to talk. Saves a style rule" },
  { key: "openTodos", title: "Open my todos", hint: "Shows the four quadrants. Press once, no hold" },
];

function General({ settings, save }: PageProps) {
  const [keys, setKeys] = useState(settings.shortcuts);
  const [problems, setProblems] = useState<string[]>([]);

  const checkProblems = useCallback(() => void ipc.shortcutProblems().then(setProblems), []);
  useEffect(checkProblems, [checkProblems]);

  const commit = (key: keyof Shortcuts) => {
    const value = keys[key].trim();
    if (!value || value === settings.shortcuts[key]) return setKeys(settings.shortcuts);
    save({ ...settings, shortcuts: { ...settings.shortcuts, [key]: value } });
    window.setTimeout(checkProblems, 200);
  };

  return (
    <>
      <h3>General</h3>
      <p className="ht-sub">Hold the talk key and speak. Let go when you are done.</p>

      <p className="ht-group">Shortcuts</p>
      {SHORTCUT_ROWS.map((r) => (
        <Row key={r.key} title={r.title} hint={r.hint}>
          <input
            className="field mono"
            value={keys[r.key]}
            spellCheck={false}
            aria-label={`${r.title} shortcut`}
            onChange={(e) => setKeys({ ...keys, [r.key]: e.target.value })}
            onBlur={() => commit(r.key)}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        </Row>
      ))}
      <p className="ht-note">
        Type a combination such as Alt+Shift+D. On a Mac you can also use one key alone: RightOption,
        RightControl, RightCommand or RightShift to dictate, and that key plus a letter for the others (the
        letter's position on a US keyboard). Tap
        it twice to keep listening hands-free, and press it again to finish. Esc cancels.
      </p>
      {problems.length > 0 && (
        <div className="ht-warn" role="alert">
          These shortcuts could not be set, usually because another app uses them: {problems.join("; ")}
        </div>
      )}

      <p className="ht-group">Dictation</p>
      <Row title="Clean up my text" hint="Off types your exact words">
        <Switch on={settings.cleanUpText} label="Clean up my text" onChange={(v) => save({ ...settings, cleanUpText: v })} />
      </Row>
      <Row title="Find todos in what I say" hint="Adds a todo when you commit to something">
        <Switch on={settings.findTodos} label="Find todos in what I say" onChange={(v) => save({ ...settings, findTodos: v })} />
      </Row>

      <p className="ht-group">Sounds</p>
      <Row title="Sounds" hint="Soft cues for start, stop, typed, saved and errors">
        <Switch on={settings.sounds} label="Sounds" onChange={(v) => save({ ...settings, sounds: v })} />
      </Row>
      {settings.sounds && (
        <>
          <Row title="Sound set" hint="Pick the one you like. Choosing one plays it">
            <span className="ht-acts">
              <select
                className="field"
                value={settings.soundSet}
                aria-label="Sound set"
                onChange={(e) => {
                  const soundSet = e.target.value as SettingsData["soundSet"];
                  void save({ ...settings, soundSet });
                  void ipc.playSound("todo", soundSet);
                }}
              >
                <option value="soft">Soft</option>
                <option value="wood">Wood</option>
                <option value="glass">Glass</option>
              </select>
              <button className="ht-link" onClick={() => void ipc.playSound("todo")}>
                Play
              </button>
            </span>
          </Row>
          <Row title="Volume" hint="On top of your system volume">
            <select
              className="field"
              value={String(settings.soundVolume)}
              aria-label="Sound volume"
              onChange={(e) => {
                // The preview uses the saved volume, so wait for the save to finish.
                void save({ ...settings, soundVolume: Number(e.target.value) }).then(() => ipc.playSound("todo"));
              }}
            >
              <option value="0.3">Quiet</option>
              <option value="0.6">Normal</option>
              <option value="1">Loud</option>
            </select>
          </Row>
        </>
      )}

      <p className="ht-group">Todo reminders</p>
      <Row title="Remind me on the due date at" hint="For todos with a date but no time">
        <input
          className="field"
          type="time"
          value={settings.reminderTime}
          aria-label="Reminder time"
          onChange={(e) => e.target.value && save({ ...settings, reminderTime: e.target.value })}
        />
      </Row>
      <Row title="Morning summary" hint="One notification with today and overdue. Todos with a date but no time are not reminded one by one">
        <Switch on={settings.morningSummary} label="Morning summary" onChange={(v) => save({ ...settings, morningSummary: v })} />
      </Row>
      <Row title="Reminder chime" hint={settings.sounds ? "A gentle chime with each reminder" : "Sounds are switched off above"}>
        <span className="ht-acts">
          <button className="ht-link" onClick={() => void ipc.playSound("reminder")}>
            Play
          </button>
          <Switch on={settings.reminderSound} label="Reminder chime" onChange={(v) => save({ ...settings, reminderSound: v })} />
        </span>
      </Row>
    </>
  );
}

type ModelsProps = PageProps & {
  hasKey: boolean | null;
  askedForKey: boolean;
  onKeyChange: (saved: boolean) => void;
};

function Models({ settings, save, hasKey, askedForKey, onKeyChange }: ModelsProps) {
  const choice = (mode: SettingsData["mode"], title: string, text: string) => (
    <button
      className={settings.mode === mode ? "is-on" : ""}
      aria-pressed={settings.mode === mode}
      onClick={() => save({ ...settings, mode })}
    >
      <b>
        {title} {settings.mode === mode && <span className="tag">Selected</span>}
      </b>
      <p>{text}</p>
    </button>
  );
  return (
    <>
      <h3>AI models</h3>
      <p className="ht-sub">Choose where your voice is turned into text.</p>
      {settings.mode === "cloud" && hasKey === false && (
        <div className="ht-banner" role="alert">
          <div>
            <b>{askedForKey ? "Dictation needs a Groq API key first." : "One step left: add your Groq API key."}</b>
            <span>
              {askedForKey ? "That is why this window opened instead of listening. " : ""}
              Create a free key at console.groq.com, paste it below and press Save. Then hold the shortcut
              again.
            </span>
          </div>
        </div>
      )}

      <p className="ht-group">Where the AI runs</p>
      <div className="ht-choice">
        {choice("cloud", "Cloud", "Fastest. Audio goes to Groq with your own key.")}
        {choice("local", "Local", "Private. Everything stays on this computer.")}
      </div>

      <p className="ht-group">Cloud</p>
      <ApiKey saved={hasKey} onChange={onKeyChange} focus={askedForKey} />
      <Row title="Speech model">
        <span className="field mono">{settings.speechModel}</span>
      </Row>
      <Row title="Cleanup model">
        <span className="field mono">{settings.cleanupModel}</span>
      </Row>

      <p className="ht-group">Local</p>
      <Row title="Speech model" hint="Parakeet v3, downloaded once">
        <span className="tag s">Later build step</span>
      </Row>
    </>
  );
}

function Learnings() {
  const [items, setItems] = useState<Learning[]>([]);
  const [draft, setDraft] = useState("");

  const refresh = useCallback(() => void ipc.listLearnings().then(setItems), []);
  useEffect(() => {
    refresh();
    return ipc.on("learnings-changed", refresh);
  }, [refresh]);

  const add = () => {
    if (!draft.trim()) return;
    void ipc.addLearning(draft);
    setDraft("");
  };

  return (
    <>
      <h3>Learnings</h3>
      <p className="ht-sub">Style rules Hashtype follows every time it cleans up your text.</p>
      <p className="ht-group">Add a rule</p>
      <div className="ht-addrow">
        <input
          className="field"
          placeholder="For example: write numbers as digits"
          value={draft}
          aria-label="New learning"
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
        />
        <button className="btn dk compact" onClick={add} disabled={!draft.trim()}>
          Add
        </button>
      </div>
      <p className="ht-group">Your rules</p>
      {items.length === 0 && <div className="ht-empty">No rules yet.</div>}
      {items.map((l) => (
        <div key={l.id} className={`ht-lrow${l.enabled ? "" : " off"}`}>
          <span>{l.text}</span>
          <button className="ht-link" onClick={() => void ipc.deleteLearning(l.id)}>
            Delete
          </button>
          <Switch on={l.enabled} label={`Use rule: ${l.text}`} onChange={(v) => void ipc.updateLearning(l.id, { enabled: v })} />
        </div>
      ))}
    </>
  );
}

function ApiKey({
  saved,
  onChange,
  focus,
}: {
  saved: boolean | null;
  onChange: (saved: boolean) => void;
  focus: boolean;
}) {
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (focus && saved === false) input.current?.focus();
  }, [focus, saved]);

  const save = () => {
    setError("");
    ipc
      .setApiKey(draft)
      .then(() => {
        setDraft("");
        onChange(true);
      })
      .catch((e) => setError(String(e)));
  };
  const remove = () => {
    setError("");
    ipc
      .deleteApiKey()
      .then(() => onChange(false))
      .catch((e) => setError(String(e)));
  };

  return (
    <>
      <Row
        title="Groq API key"
        hint={saved ? "Saved in your system keychain" : "Create one at console.groq.com. It is stored in your system keychain"}
      >
        {saved ? (
          <span className="ht-acts">
            <span className="field mono">gsk_••••••••</span>
            <button className="ht-link" onClick={remove}>
              Remove
            </button>
          </span>
        ) : (
          <span className="ht-acts">
            <input
              ref={input}
              className="field mono"
              type="password"
              placeholder="gsk_..."
              value={draft}
              autoComplete="off"
              spellCheck={false}
              aria-label="Groq API key"
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && draft.trim() && save()}
            />
            <button className="btn dk compact" onClick={save} disabled={!draft.trim()}>
              Save
            </button>
          </span>
        )}
      </Row>
      {error && (
        <div className="ht-warn" role="alert">
          {error}
        </div>
      )}
    </>
  );
}

const MODE_LABEL: Record<HistoryItem["mode"], string> = {
  dictate: "Dictation",
  todo: "Todo",
  learning: "Learning",
};

function History() {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const refresh = useCallback(() => void ipc.listHistory().then(setItems), []);
  useEffect(() => {
    refresh();
    return ipc.on("history-changed", refresh);
  }, [refresh]);

  const when = (at: number) =>
    new Date(at * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });

  return (
    <>
      <h3>History</h3>
      <p className="ht-sub">Everything you say, kept only on this computer for 30 days.</p>
      {items.length === 0 ? (
        <div className="ht-empty">Nothing yet. Hold the dictate shortcut and speak.</div>
      ) : (
        <>
          <div className="ht-set" style={{ borderTop: 0 }}>
            <span className="ht-sub">{items.length} saved</span>
            <button className="ht-link" onClick={() => void ipc.clearHistory()}>
              Clear history
            </button>
          </div>
          {items.map((h) => (
            <div key={h.id} className="ht-hist">
              <div className="m">
                {when(h.at)} <span className="tag s">{MODE_LABEL[h.mode]}</span>
              </div>
              <div className="t">{h.text}</div>
              {h.raw !== h.text && <div className="raw">Said: {h.raw}</div>}
            </div>
          ))}
        </>
      )}
    </>
  );
}
