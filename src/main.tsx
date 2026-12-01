import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/inter/700.css";
import "@fontsource/inter-tight/500.css";
import "@fontsource/inter-tight/600.css";
import "@fontsource/ibm-plex-mono/500.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/controls.css";
import "./styles/app.css";
import { windowName } from "./lib/ipc";
import { Settings } from "./windows/Settings";
import { Todos } from "./windows/Todos";
import { Pill } from "./windows/Pill";

// One web bundle serves all three windows. The window's label picks the screen.
const screens = { settings: Settings, todos: Todos, pill: Pill };
const name = windowName();
const Screen = screens[name] ?? Settings;
if (name === "pill") document.body.classList.add("ht-pillwin");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Screen />
  </React.StrictMode>,
);
