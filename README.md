# Hashtype

Open-source voice dictation for macOS, Windows and Linux. Hold a key, speak, and clean text is typed wherever your cursor is. It runs in the cloud with your own key, or fully on your computer.

Hashtype is built by [Hashtrust](https://hashtrust.ai) and released under the MIT license.

> **Status: early skeleton.** The app shell, settings, todo panel and shortcuts work. Recording, speech-to-text and typing are not connected yet. See the roadmap below.

## What it will do

- **Dictate anywhere.** Hold a shortcut, speak, let go. Cleaned-up text appears at your cursor in any app.
- **Clean up what you said.** Filler words, false starts and corrections are removed, and punctuation is added.
- **Voice todos.** A second shortcut saves a todo. Todos sit in four quadrants (Do, Schedule, Delegate, Limit) and open from the menu bar or tray.
- **Learnings.** A third shortcut teaches a style rule, such as "never use exclamation marks", that Hashtype follows from then on.
- **Cloud or local.** Cloud uses Groq with your own API key. Local uses Parakeet or Whisper (whisper.cpp) on your machine, so nothing leaves it.

## What works today

| Part | State |
| --- | --- |
| Menu bar / tray icon with Open todos, Settings and Quit | Works |
| Four global shortcuts (dictate, todo, learning, open todos) | Work, with placeholder key combinations |
| Todo panel: add, tick, delete with undo, drag or press 1 to 4 to move between quadrants | Works |
| Settings: shortcuts, switches, cloud or local choice | Saved, not all acted on yet |
| Learnings: add, switch off, delete | Saved, not applied yet |
| Listening pill | Appears while a shortcut is held |
| Recording, transcription, cleanup, typing into other apps | Not built yet |
| Reminders, recurring todos, sounds, history | Not built yet |

The default shortcuts are `Alt+Shift+D`, `Alt+Shift+T`, `Alt+Shift+L` and `Alt+Shift+Q` for now. The planned defaults are Right Option on macOS and Right Ctrl on Windows and Linux, alone to dictate and with T, L or Q for the others. Those need a lower-level key listener that comes with the recording step.

## Roadmap

1. Skeleton (this stage)
2. Core loop on macOS with cloud speech-to-text and cleanup
3. Cleanup quality test set
4. Local mode
5. Learnings, voice todos, reminders, sounds and polish
6. macOS public release
7. Windows
8. Linux

## Develop

You need [Rust](https://rustup.rs), [Node.js 22](https://nodejs.org) and [pnpm](https://pnpm.io). On Linux, also install the [Tauri system libraries](https://tauri.app/start/prerequisites/#linux).

```sh
pnpm install
pnpm tauri dev      # run the desktop app with live reload
pnpm dev            # UI only, in a browser, with sample data
pnpm tauri build    # make an installer for your platform
```

In the browser, add `?w=todos` or `?w=pill` to the address to see the other two screens.

## How the code is laid out

```
src/                 Web UI (React and TypeScript)
  windows/           One file per window: Settings, Todos, Pill
  lib/ipc.ts         Every call into the Rust core, with sample data for the browser
  styles/            Hashtrust design tokens and app controls, plus the app layout
src-tauri/src/       Rust core (Tauri 2)
  store.rs           Settings, todos and learnings as JSON files in the config folder
  commands.rs        Commands the UI can call
  shortcuts.rs       The four global shortcuts
  tray.rs            Menu bar and tray icon
  windows.rs         Showing and placing the windows
```

Your data stays on your computer, in the app's config folder (`ai.hashtrust.hashtype`).

## License

MIT. See [LICENSE](LICENSE).
