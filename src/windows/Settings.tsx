import { useCallback, useEffect, useRef, useState } from "react";
import * as ipc from "../lib/ipc";
import { Mark } from "../lib/Mark";
import type { HistoryItem, Learning, ModelStatus, Settings as SettingsData, Shortcuts, Term, UpdateStatus } from "../lib/types";

// Single-key shortcuts work on macOS and Windows, and for dictate alone on Linux under X11.
const onMac = /Mac/i.test(navigator.userAgent);
const onLinux = !onMac && !/Windows/i.test(navigator.userAgent);
const singleKeys = onMac
  ? "RightOption, RightControl, RightCommand or RightShift"
  : "RightControl, RightShift or RightAlt";

type Page = "General" | "AI models" | "Learnings" | "Dictionary" | "History";
const PAGES: Page[] = ["General", "AI models", "Learnings", "Dictionary", "History"];

function Switch({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button className="switch" role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)} />
  );
}

// `live` has screen readers announce the hint when it changes.
function Row({ title, hint, live, children }: { title: string; hint?: string; live?: boolean; children: React.ReactNode }) {
  return (
    <div className="ht-set">
      <div>
        {title}
        {hint && <small role={live ? "status" : undefined}>{hint}</small>}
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
  // The local speech model, which local mode cannot work without.
  const [model, setModel] = useState<ModelStatus | null>(null);
  const [askedForModel, setAskedForModel] = useState(false);
  useEffect(() => {
    void ipc.localModelStatus().then(setModel);
    return ipc.on<ModelStatus>("model-status", setModel);
  }, []);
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
        } else if (notice === "missing-model") {
          setPage("AI models");
          setAskedForModel(true);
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
  const needsModel = settings.mode === "local" && model !== null && model.state !== "ready";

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
        {needsModel && page !== "AI models" && (
          <div className="ht-banner" role="status">
            <div>
              <b>One step left: download the local speech model.</b>
              <span>Local dictation will not work until it is on this computer.</span>
            </div>
            <button className="btn dk compact" onClick={() => setPage("AI models")}>
              Download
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
            model={model}
            askedForModel={askedForModel && needsModel}
            onKeyChange={(saved) => {
              setHasKey(saved);
              if (saved) setAskedForKey(false);
            }}
          />
        )}
        {page === "Learnings" && <Learnings />}
        {page === "Dictionary" && <Dictionary />}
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
      {onLinux ? (
        <p className="ht-note">
          Type a combination such as Alt+Shift+D. In an X11 session dictate can also be one key alone: {singleKeys}.
          Tap it twice to keep listening hands-free, and press it again to finish. Esc cancels.
        </p>
      ) : (
        <p className="ht-note">
          Type a combination such as Alt+Shift+D, or use one key alone: {singleKeys} to dictate, and that key
          plus a letter for the others{onMac && " (the letter's position on a US keyboard)"}. Tap it twice to
          keep listening hands-free, and press it again to finish. Esc cancels.
        </p>
      )}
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
      <Row title="Quiet in Do Not Disturb" hint={
          onMac
            ? "The reminder uses a system sound, which your Mac leaves out in a Focus. Switch off to always hear the Hashtype chime"
            : onLinux
              ? "No chime while Do Not Disturb is on. Your system already holds the notification back"
              : "No chime during a full-screen app, a presentation or quiet hours. Windows does not tell apps about the Do Not Disturb switch itself"
        }>
        <Switch on={settings.quietInFocus} label="Quiet in Do Not Disturb" onChange={(v) => save({ ...settings, quietInFocus: v })} />
      </Row>

      <Updates settings={settings} save={save} />
    </>
  );
}

function updateHint(u: UpdateStatus) {
  switch (u.state) {
    case "off":
      return "This build does not update itself. New versions are on GitHub";
    case "checking":
      return "Looking for a new version";
    case "current":
      return "You have the latest version";
    case "available":
      return u.asksPassword
        ? `Version ${u.version} is available. Installing asks for your computer's password`
        : `Version ${u.version} is available`;
    case "installing":
      return `Installing version ${u.version}. Hashtype restarts when it is done`;
    case "error":
      return u.error ?? "Could not look for updates";
    default:
      return "New versions come from GitHub and are verified before they are installed";
  }
}

function Updates({ settings, save }: PageProps) {
  const [update, setUpdate] = useState<UpdateStatus | null>(null);
  useEffect(() => {
    void ipc.updateStatus().then(setUpdate);
    return ipc.on<UpdateStatus>("update-status", setUpdate);
  }, []);
  if (!update) return null;
  const busy = update.state === "checking" || update.state === "installing";
  const canInstall = update.state === "available" || (update.state === "error" && !!update.version);

  return (
    <>
      <p className="ht-group">Updates</p>
      {update.state !== "off" && (
        <Row
          title="Update automatically"
          hint={
            !settings.autoUpdate
              ? "Off. Hashtype looks for a new version only when you press Check for updates"
              : update.asksPassword
                ? "Looks for a new version a few times a day and tells you when there is one"
                : "Looks for a new version a few times a day and installs it while Hashtype's windows are closed"
          }
        >
          <Switch on={settings.autoUpdate} label="Update automatically" onChange={(v) => save({ ...settings, autoUpdate: v })} />
        </Row>
      )}
      <Row title={`Version ${update.current}`} hint={updateHint(update)} live>
        {update.state !== "off" &&
          (canInstall ? (
            <button className="ht-link" onClick={() => void ipc.installUpdate().catch(() => {})}>
              Install and restart
            </button>
          ) : (
            <button className="ht-link" disabled={busy} onClick={() => void ipc.checkForUpdate().then(setUpdate)}>
              Check for updates
            </button>
          ))}
      </Row>
    </>
  );
}

type ModelsProps = PageProps & {
  hasKey: boolean | null;
  askedForKey: boolean;
  model: ModelStatus | null;
  askedForModel: boolean;
  onKeyChange: (saved: boolean) => void;
};

function Models({ settings, save, hasKey, askedForKey, model, askedForModel, onKeyChange }: ModelsProps) {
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
  const cloud = (
    <>
      <p className="ht-group">Cloud</p>
      <ApiKey saved={hasKey} onChange={onKeyChange} focus={askedForKey} />
      <Row title="Speech model">
        <span className="field mono">{settings.speechModel}</span>
      </Row>
      <Row title="Cleanup model" hint="The larger model follows your style rules and dates more reliably">
        <select
          className="field"
          value={settings.cleanup}
          aria-label="Cleanup model"
          onChange={(e) => void save({ ...settings, cleanup: e.target.value as SettingsData["cleanup"] })}
        >
          <option value="accurate">More accurate (GPT-OSS 120B)</option>
          <option value="fast">Faster (GPT-OSS 20B)</option>
        </select>
      </Row>
    </>
  );
  const local = (
    <>
      <p className="ht-group">Local</p>
      <SpeechModel status={model} />
      <LocalCleanup settings={settings} save={save} />
    </>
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

      {settings.mode === "local" && model && model.state !== "ready" && (
        <div className="ht-banner" role="alert">
          <div>
            <b>{askedForModel ? "Local dictation needs the speech model first." : "One step left: download the speech model."}</b>
            <span>
              {askedForModel ? "That is why this window opened instead of listening. " : ""}
              It is {mb(model.total)} and downloads once. After that, speech never leaves this computer.
            </span>
          </div>
        </div>
      )}

      {/* The section for the chosen mode comes first. */}
      {settings.mode === "local" ? (
        <>
          {local}
          {cloud}
        </>
      ) : (
        <>
          {cloud}
          {local}
        </>
      )}
    </>
  );
}

const mb = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

function SpeechModel({ status }: { status: ModelStatus | null }) {
  const [error, setError] = useState("");
  useEffect(() => setError(status?.error ?? ""), [status?.error]);
  if (!status) return null;
  const run = (p: Promise<void>) => {
    setError("");
    p.catch((e) => setError(String(e)));
  };
  const part = status.state === "missing" && status.done > 0;
  const hint =
    status.state === "ready"
      ? `Parakeet v3, on this computer (${mb(status.total)})`
      : status.state === "downloading"
        ? `Downloading ${mb(status.done)} of ${mb(status.total)}`
        : part
          ? `Parakeet v3, ${mb(status.done)} of ${mb(status.total)} downloaded`
          : `Parakeet v3, ${mb(status.total)}, downloaded once`;
  return (
    <>
      <Row title="Speech model" hint={hint}>
        {status.state === "ready" ? (
          <span className="ht-acts">
            <span className="tag">Ready</span>
            <button className="ht-link" onClick={() => run(ipc.deleteLocalModel())}>
              Delete
            </button>
          </span>
        ) : status.state === "downloading" ? (
          <span className="ht-acts">
            <span className="field mono" aria-live="polite">
              {Math.floor((status.done / status.total) * 100)}%
            </span>
            <button className="ht-link" onClick={() => run(ipc.cancelLocalModelDownload())}>
              Stop
            </button>
          </span>
        ) : (
          <span className="ht-acts">
            {part && (
              <button className="ht-link" onClick={() => run(ipc.deleteLocalModel())}>
                Discard
              </button>
            )}
            <button className="btn dk compact" onClick={() => run(ipc.downloadLocalModel())}>
              {part ? "Resume" : "Download"}
            </button>
          </span>
        )}
      </Row>
      {error && <p className="ht-warn">{error}</p>}
    </>
  );
}

/** Whether an address points at this computer, so text sent there does not leave it. */
function onThisComputer(address: string) {
  try {
    const host = new URL(address.trim()).hostname.toLowerCase();
    return host === "localhost" || host.endsWith(".localhost") || host === "[::1]" || /^127(\.\d{1,3}){3}$/.test(host);
  } catch {
    return false;
  }
}

function LocalCleanup({ settings, save }: PageProps) {
  const [address, setAddress] = useState(settings.localCleanupUrl);
  // null while checking; the list once the server answered; empty with an error when it did not.
  const [models, setModels] = useState<string[] | null>(null);
  const [error, setError] = useState("");

  const check = useCallback((url: string) => {
    setModels(null);
    setError("");
    ipc
      .localCleanupModels(url)
      .then(setModels)
      .catch((e) => {
        setModels([]);
        setError(String(e));
      });
  }, []);
  useEffect(() => check(settings.localCleanupUrl), [check, settings.localCleanupUrl]);

  const saveAddress = () => {
    const url = address.trim();
    if (url && url !== settings.localCleanupUrl) void save({ ...settings, localCleanupUrl: url });
    else check(settings.localCleanupUrl);
  };
  const chosen = settings.localCleanupModel;
  const remote = !onThisComputer(settings.localCleanupUrl);
  // Keep the saved choice in the list even when the server is not running right now.
  const options = models && chosen && !models.includes(chosen) ? [chosen, ...models] : (models ?? []);

  return (
    <>
      <Row title="Cleanup address" hint="Ollama, or any OpenAI-compatible server on this computer">
        <span className="ht-acts">
          <input
            className="field mono wide"
            value={address}
            spellCheck={false}
            aria-label="Cleanup address"
            onChange={(e) => setAddress(e.target.value)}
            onBlur={saveAddress}
            onKeyDown={(e) => e.key === "Enter" && saveAddress()}
          />
          <button className="ht-link" onClick={saveAddress}>
            Check
          </button>
        </span>
      </Row>
      <Row
        title="Cleanup model"
        hint={chosen ? "Removes filler words and finds todos, like in cloud" : "Without one, your words are typed exactly as heard"}
      >
        <select
          className="field"
          value={chosen}
          aria-label="Cleanup model"
          disabled={models === null}
          onChange={(e) => save({ ...settings, localCleanupModel: e.target.value })}
        >
          <option value="">{models === null ? "Checking…" : "None"}</option>
          {options.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
        </select>
      </Row>
      {remote && (
        <p className="ht-warn" role="alert">
          This address is not on this computer. {chosen ? "Your" : "If you choose a cleanup model, your"} dictated
          text, todos and learnings {chosen ? "are" : "will be"} sent there for cleanup. Your voice still stays here.
        </p>
      )}
      {error && (
        <p className="ht-warn">
          {error} To clean up text locally, install Ollama from ollama.com, then run{" "}
          <span className="mono">ollama pull gemma3:4b</span> and press Check.
        </p>
      )}
      {!error && models !== null && models.length === 0 && (
        <p className="ht-warn">
          The server is running but has no models. Run <span className="mono">ollama pull gemma3:4b</span> and press
          Check.
        </p>
      )}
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

function Dictionary() {
  const [items, setItems] = useState<Term[]>([]);
  const [word, setWord] = useState("");
  const [heard, setHeard] = useState("");
  const [error, setError] = useState("");
  const wordInput = useRef<HTMLInputElement>(null);

  const refresh = useCallback(() => void ipc.listTerms().then(setItems), []);
  useEffect(() => {
    refresh();
    return ipc.on("terms-changed", refresh);
  }, [refresh]);

  // True while a word is being saved, so a second Enter cannot send it twice.
  const [saving, setSaving] = useState(false);
  const add = () => {
    if (!word.trim() || saving) return;
    setError("");
    setSaving(true);
    ipc
      .addTerm(word, heard)
      .then(() => {
        setWord("");
        setHeard("");
        wordInput.current?.focus();
      })
      .catch((e) => setError(String(e)))
      .finally(() => setSaving(false));
  };
  const onEnter = (e: React.KeyboardEvent) => e.key === "Enter" && add();

  return (
    <>
      <h3>Dictionary</h3>
      <p className="ht-sub">Names and terms Hashtype should always spell your way.</p>
      <p className="ht-group">Add a word</p>
      <div className="ht-addrow">
        <input
          ref={wordInput}
          className="field"
          placeholder="Spelled like this, for example Hashtrust"
          value={word}
          aria-label="Word or name"
          readOnly={saving}
          spellCheck={false}
          onChange={(e) => setWord(e.target.value)}
          onKeyDown={onEnter}
        />
        <input
          className="field"
          placeholder="Sounds like (optional)"
          value={heard}
          aria-label="Sounds like"
          readOnly={saving}
          spellCheck={false}
          onChange={(e) => setHeard(e.target.value)}
          onKeyDown={onEnter}
        />
        <button className="btn dk compact" onClick={add} disabled={!word.trim() || saving}>
          Add
        </button>
      </div>
      <p className="ht-note">
        If a word keeps coming out wrong, put the wrong spelling under Sounds like, with commas between several. Hashtype
        replaces it every time, even with cleanup switched off.
      </p>
      {error && (
        <p className="ht-warn" role="alert">
          {error}
        </p>
      )}
      <p className="ht-group">Your words</p>
      {items.length === 0 && <div className="ht-empty">No words yet.</div>}
      {items.map((t) => (
        <div key={t.id} className="ht-lrow">
          <span>
            {t.word}
            {t.heardAs.length > 0 && <small className="ht-heard">Sounds like: {t.heardAs.join(", ")}</small>}
          </span>
          <button className="ht-link" aria-label={`Delete ${t.word}`} onClick={() => void ipc.deleteTerm(t.id)}>
            Delete
          </button>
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
