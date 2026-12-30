import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { speak, type Language } from "./lang";
import "./styles.css";

// Kept here too, so the first picture is already in the right language.
await speak((localStorage.getItem("language") ?? "en") as Language).catch(() => {});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
