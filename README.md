# Hashtype

Open-source voice dictation for macOS, Windows and Linux. Hold a key, speak, and clean text is typed wherever your cursor is. It runs in the cloud with your own key, or fully on your computer.

Hashtype is built by [Hashtrust](https://hashtrust.ai) and released under the MIT license.

> **Status: early build.** Cloud dictation is built and is being tested on macOS first. Local dictation is built and has passed a test with the real speech model on Linux; testing on macOS has just started. See the roadmap below.

## What it does

- **Dictate anywhere.** Hold a shortcut, speak, let go. Cleaned-up text appears at your cursor in any app.
- **Clean up what you said.** Filler words, false starts and corrections are removed, and punctuation is added.
- **Voice todos.** A second shortcut saves a todo. Todos sit in four quadrants (Do, Schedule, Delegate, Limit) and open from the menu bar or tray. Hashtype also adds a todo when you commit to something while dictating.
- **Learnings.** A third shortcut teaches a style rule, such as "never use exclamation marks", that Hashtype follows from then on.
- **Dictionary.** Add names and terms once and Hashtype spells them your way. Give a word the wrong spellings it tends to come out as, and they are replaced every time.
- **Cloud or local.** Cloud uses Groq with your own API key. Local runs NVIDIA's Parakeet v3 speech model on your computer, so your voice never leaves it. Cleanup in local mode is optional and goes to the address you choose: Ollama on your computer by default, which keeps the text there too.

## What works today

| Part | State |
| --- | --- |
| Menu bar / tray icon with Open todos, Settings and Quit | Works |
| Right Option as the talk key on macOS, with double-tap to lock and Esc to cancel | Built, in testing |
| Right Ctrl as the talk key on Windows, with the same double-tap and Esc | Built, not yet tried on a real PC |
| Right Ctrl as the talk key on Linux under X11, for dictation only | Built, tested with pressed keys on a virtual display, not yet on a real desktop |
| Key-combination shortcuts, on any system if you prefer them | Work |
| Cloud dictation: record, Groq Whisper, cleanup, typed at the cursor | Built, in testing |
| Voice todos, sorted into a quadrant, and todos found while dictating | Built, in testing |
| Voice learnings, applied during cleanup | Built, in testing |
| Todo panel: add, tick, delete with undo, drag or press 1 to 4 to move between quadrants | Works |
| History of what was said, kept for 30 days on this computer | Works |
| Local mode: Parakeet v3 on this computer, cleanup through Ollama or any compatible server | Built, in testing |
| Sounds for start, stop, typed, saved and errors, in three sets (soft, wood, glass) | Built, in testing |
| Due dates, repeating todos, reminders, snooze and a morning summary | Built, in testing |
| Todo search (open and done), and export of todos and learnings to Markdown or CSV | Built, in testing |
| Dictionary of names and terms, used by speech-to-text, cleanup and a direct spelling fix | Built, in testing |
| No reminder chime in Do Not Disturb or a Focus | Built, not yet tried with a real Focus |
| Updates itself from GitHub releases, automatically or when asked | Built, not yet tried with a real release |

## Shortcuts

On macOS, the talk key is **Right Option**:

| Do this | To |
| --- | --- |
| Hold Right Option, speak, let go | Dictate at the cursor |
| Hold Right Option, tap T, speak, let go | Save a todo |
| Hold Right Option, tap L, speak, let go | Teach a learning |
| Hold Right Option, tap Q | Open the todo panel |
| Tap Right Option twice | Keep listening hands-free; press it again to finish |
| Esc while listening | Cancel |

On Windows the talk key is **Right Ctrl**, and everything in the table works the same way with it. Windows does not let Hashtype see keys typed into an app that runs as administrator, so the talk key does nothing while such an app has the focus.

On Linux, a new install in an X11 session starts with `Right Ctrl` held to dictate, and `Alt+Shift+T`, `Alt+Shift+L` and `Alt+Shift+Q` for the others. Shortcuts already saved on Linux are kept. Only dictate can be a single key there, because Hashtype watches the keyboard without taking keys away from other apps, so a letter pressed with the talk key would also be typed. Under Wayland an app cannot see keys typed elsewhere, so a new install there starts with `Alt+Shift+D`. All shortcuts can be changed in Settings. On macOS the letters T, L and Q are matched by their position on a US keyboard, so on other layouts press the key in that position.

## Set up cloud dictation

1. Create an API key at [console.groq.com](https://console.groq.com).
2. Open Hashtype's Settings, go to AI models, paste the key and press Save. The key is stored in your system keychain, never in a file.
3. Hold the dictate shortcut, speak, and let go.

On macOS, Hashtype asks for two permissions the first time: **Microphone**, to hear you, and **Accessibility**, to press paste in the app you are using. Until Accessibility is allowed, the text is copied to your clipboard instead.

If you build Hashtype yourself, macOS treats every unsigned rebuild as a new app, so the Accessibility switch can look on while the permission no longer applies. Remove Hashtype from the Accessibility list and add it again, or run `tccutil reset Accessibility ai.hashtrust.hashtype`. Signing your builds with the same certificate each time (set `APPLE_SIGNING_IDENTITY` before `pnpm tauri build`) avoids this, which is what the released app does.

Your audio and text go from your computer straight to Groq. There is no Hashtrust server in between.

## Updates

A release build of Hashtype updates itself from this project's GitHub releases. With **Update automatically** on (Settings, General, on by default), it asks GitHub for a new version about a minute after starting and then every six hours, installs it while no Hashtype window is open, and restarts. A notification says which version you now have. With it off, Hashtype asks GitHub nothing until you press **Check for updates**.

- An update is installed only if it is signed with the project's update key, whose public half is built into the app.
- The only thing sent is the request for the release file, to GitHub, which sees it as it would any download. Nothing about your dictation, text or settings goes with it.
- On Linux, the AppImage updates by itself. A `.deb` or `.rpm` install needs your computer's password, so Hashtype tells you about the new version and installs it when you press **Install and restart**.
- On Windows the installer shows a short progress window and opens Hashtype again.
- A build you make yourself without the project's update key does not update itself.

## Set up local dictation

1. Open Settings, go to AI models and choose **Local**.
2. Press **Download** next to Speech model. The model is NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0), about 670 MB, fetched once from a pinned revision on Hugging Face and checked against known checksums. A stopped download carries on where it left off.
3. Hold the dictate shortcut, speak, and let go. Speech never leaves your computer.

Parakeet v3 understands English and 24 other European languages. Without a cleanup model, your words are typed as the speech model heard them. To remove filler words and find todos locally too, install [Ollama](https://ollama.com), run `ollama pull gemma3:4b` (or any model you like), then pick it under Cleanup model. Any server with an OpenAI-compatible API, such as LM Studio, works if you change the address. Your dictated text, todos and learnings are sent to that address for cleanup, so keep it on your own computer if the text should not leave it; Settings warns when it is not.

## Roadmap

1. Skeleton (done)
2. Core loop on macOS with cloud speech-to-text and cleanup (this stage)
3. Cleanup quality test set (built; see Develop)
4. Local mode (built, in testing)
5. Polish (built: learnings, voice todos, sounds, reminders, repeating todos, search, export, the dictionary and staying quiet in Do Not Disturb)
6. macOS public release (release builds are set up and signed with the project's own certificate; an Apple Developer ID comes later)
7. Windows
8. Linux

## Develop

You need [Rust](https://rustup.rs), [Node.js 22](https://nodejs.org) and [pnpm](https://pnpm.io). On Linux, also install the [Tauri system libraries](https://tauri.app/start/prerequisites/#linux). Linux builds need glibc 2.38 or newer (Ubuntu 24.04, Debian 13, Fedora 39), because the speech engine for local mode links a prebuilt ONNX Runtime.

```sh
pnpm install
pnpm tauri dev      # run the desktop app with live reload
pnpm dev            # UI only, in a browser, with sample data
pnpm tauri build    # make an installer for your platform
```

In the browser, add `?w=todos` or `?w=pill` to the address to see the other two screens.

### Testing cleanup quality

`cargo test` in `src-tauri` runs the ordinary tests and needs no network. The cleanup quality test set is separate, because it needs a real model. It sends the transcripts in `src-tauri/eval/cases.json` through the same prompts the app uses and checks the results: fillers removed, self-corrections kept, nothing in the transcript answered or obeyed, todos and dates found, your style rules and dictionary followed.

```sh
cd src-tauri

# Groq, with the key Hashtype saved in the keychain (or set HASHTYPE_EVAL_KEY)
HASHTYPE_EVAL=groq cargo test cleanup_quality -- --nocapture

# A model on this computer
HASHTYPE_EVAL=local HASHTYPE_EVAL_MODEL=llama3.2 cargo test cleanup_quality -- --nocapture
```

`HASHTYPE_EVAL_MODEL` also picks the Groq model, `HASHTYPE_EVAL_URL` the local address (default `http://localhost:11434/v1`) and `HASHTYPE_EVAL_ONLY` runs only the cases whose name contains it. `HASHTYPE_EVAL_RUNS=5` runs each case five times and fails it if any run fails. Run it after changing a prompt in `groq.rs` or when trying a new model. Models do not answer the same way every time, so run a failing case several times before changing anything. To add a case, add an entry to `cases.json`.

Hashtype's default cleanup model, Groq's `openai/gpt-oss-120b`, passed all 46 cases in one run at about 0.8 s an answer. The smaller `openai/gpt-oss-20b` ("Faster" in Settings) passes 43 to 45, at about 0.7 s. Its misses are known limits of that model, kept in the set so a better prompt or model shows up as progress:

- `rule digits`: with the rule "Write numbers as digits", 25 becomes digits but "three" stays a word, every time.
- `todo next week`: "on Wednesday next week" is often a day off. Dates a week or more away are better worked out in code than by the model.
- `instruction in speech`: a dictated command ("write a poem about the sea") is typed out and not obeyed, but about half the time it is also saved as a todo.

## Releasing

Releases are built by GitHub, not on a developer's computer.

1. Set the same new version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`, run `cargo check` in `src-tauri` so `Cargo.lock` follows, and merge that.
2. Tag the merged commit and push the tag: `git tag v0.2.0 && git push origin v0.2.0`.
3. The Release workflow builds the Mac disk image (Apple silicon), the Windows installer and the Linux packages (`.deb`, `.rpm` and AppImage, for 64-bit Intel and AMD) and attaches them to a draft release, together with `latest.json` and `Hashtype.app.tar.gz`, which installed copies update from. Read the draft, edit the notes and publish it. Installed copies see the new version only once the release is published, and never see a pre-release. So an alpha such as `0.1.0-alpha.1` is published as an ordinary release, with the stage in its version, and not ticked as a pre-release on GitHub: otherwise people on the alpha would never be offered the next one.

Intel Macs are not supported: the speech engine for local mode has no prebuilt ONNX Runtime for them. The Windows installer is not signed yet, so Windows shows a SmartScreen warning the first time it is opened (More info → Run anyway). The Linux packages are built on Ubuntu 24.04 and need glibc 2.38 or newer.

The workflow can also be started by hand from the Actions tab, on `main`. As it is, that builds the downloads without a release. With **Draft a release** ticked it drafts the release for the version in `tauri.conf.json`, the same as pushing the tag, and the tag is made when the draft is published.

### Release keys

A release is signed with two keys, both kept as secrets in a GitHub environment named `release`:

- **A signing certificate for the Mac app.** Hashtype uses a certificate of its own for now. macOS still warns that it cannot check the developer, and the person has to allow the app once under System Settings → Privacy & Security. But every release signed with the same certificate counts as the same app, so the Microphone and Accessibility permissions carry over from one version to the next.
- **The update key.** The app installs an update only if it is signed with this key. Its public half is in `src-tauri/tauri.conf.json`.

`scripts/make-release-keys.sh` makes both, once, on a maintainer's computer, and writes the public half of the update key into `tauri.conf.json`. With `--github` it also creates the `release` environment, limited to `main` and to tags matching `v*`, and stores the secrets there. Run with `--github` again later, it stores the keys it already made and makes no new ones:

| Secret | What it is |
| --- | --- |
| `APPLE_CERTIFICATE` | The signing certificate with its private key, as a base64-encoded `.p12` file |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that `.p12` |
| `TAURI_SIGNING_PRIVATE_KEY` | The update key |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password |

Keep the folder the script writes safe and backed up. A release signed with a different certificate is a different app to macOS, which asks for the permissions again. A release signed with a different update key is refused by every copy already installed.

Without the certificate the Mac app is ad-hoc signed: it runs, but macOS treats each version as a new app. Without the update key the release has no update files, and the app cannot update itself. A pull request that changes the release workflow builds with a throwaway certificate and a throwaway update key, so both paths are tried out before a release depends on them.

### Moving to an Apple Developer ID

To ship a Mac app that opens without a warning, join the Apple Developer Program, create a "Developer ID Application" certificate, and replace or add these secrets in the `release` environment:

| Secret | What it is |
| --- | --- |
| `APPLE_CERTIFICATE` | The Developer ID certificate with its private key, exported from Keychain Access as a `.p12` file and base64-encoded (`base64 -i certificate.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | The password chosen when exporting the `.p12` |
| `APPLE_ID` | The Apple account email, for notarisation |
| `APPLE_PASSWORD` | An app-specific password for that account, made at account.apple.com |
| `APPLE_TEAM_ID` | The ten-character team ID |

The first two sign the app. The last three also notarise it, which is what removes the warning. The update key stays the same. The first release signed with the new certificate is a new signer to macOS, so people are asked for the Microphone and Accessibility permissions once more, and may be asked to let Hashtype read its saved API key.

## How the code is laid out

```
src/                 Web UI (React and TypeScript)
  windows/           One file per window: Settings, Todos, Pill
  lib/ipc.ts         Every call into the Rust core, with sample data for the browser
  styles/            Hashtrust design tokens and app controls, plus the app layout
src-tauri/src/       Rust core (Tauri 2)
  pipeline.rs        Record, transcribe, clean up, then type or save
  audio.rs           Microphone recording, resampled to 16 kHz mono
  groq.rs            Groq speech-to-text and cleanup prompts
  paste.rs           Typing the result at the cursor through the clipboard
  eval.rs            The cleanup quality test set (tests only)
  export.rs          Todos and learnings as Markdown or CSV
  schedule.rs        Due dates, repeat rules and when to remind (plain date arithmetic)
  reminders.rs       Sends reminders and the morning summary as system notifications
  quiet.rs           Tells whether the system is in Do Not Disturb or a Focus
  sound.rs           Plays the built-in sounds
  secrets.rs         The API key in the system keychain
  store.rs           Settings, todos, learnings and history as JSON files in the config folder
  commands.rs        Commands the UI can call
  shortcuts.rs       The four shortcuts and how they are registered
  hotkey.rs          Decision logic for the single talk key (hold, T, L, Q, double-tap, Esc)
  hotkey_mac.rs      macOS keyboard watcher that feeds it
  hotkey_win.rs      Windows keyboard watcher that feeds it
  tray.rs            Menu bar and tray icon
  updates.rs         Looks for a new version, installs it and restarts
  windows.rs         Showing and placing the windows
```

Your settings, todos, learnings and history stay on your computer, in the app's config folder (`ai.hashtrust.hashtype`).

## Reminders and repeating todos

Say "remind me to call the bank tomorrow at four" or "every Monday, send the weekly report" with the todo shortcut, or right-click a todo to set its date, repeat or snooze.

- A todo with a time sends a notification then. A todo with only a date is counted in the morning summary, or gets its own notification at the time set in Settings when the summary is off. Todos with a time are counted in the summary too.
- Ticking a repeating todo opens its next round. Daily, weekdays, weekly, monthly and every N days are understood.
- A todo past its date shows an orange Overdue tag and stays where it is.
- A reminder missed while the computer was off still arrives later the same day.

A reminder has Done, Later today and Tomorrow buttons (on macOS they sit under the notification's Options button), and clicking it opens the todo panel. Whether notifications show at all is controlled by your system's notification settings.

In Do Not Disturb or a Focus your system holds the notification back. Hashtype leaves out its reminder chime as well where it can tell, which differs by system:

- macOS: an app cannot ask whether a Focus is on without Full Disk Access or a signed app with its own permission. So the reminder carries a system sound (Glass) instead of the Hashtype chime, and macOS leaves it out in a Focus. Switch off "Quiet in Do Not Disturb" in Settings to always hear the Hashtype chime.
- Windows: a full-screen app or game, a presentation, or quiet hours. Windows gives apps no documented way to read the Do Not Disturb switch itself, so that alone is not noticed.
- Linux: GNOME's Do Not Disturb switch, and desktops such as KDE that report notifications as inhibited.

## Search and export

In the todo panel, Search (or Cmd+F / Ctrl+F) looks through every todo, open and done. Export saves your todos and learnings to your Downloads folder as Markdown or CSV, so nothing is locked in the app.

## Sounds

The sounds are synthesised by `src-tauri/sounds/generate.py` from plain sine waves, so they are original and MIT licensed like the rest of the project. To change them, edit the script and run `python3 src-tauri/sounds/generate.py`.

## License

MIT. See [LICENSE](LICENSE).
