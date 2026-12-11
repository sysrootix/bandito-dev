import { createRoot } from "react-dom/client";
import "@fontsource-variable/geist";
import "@fontsource-variable/jetbrains-mono";
import "./styles.css";
import App from "./App";

document.addEventListener("contextmenu", (event) => {
  const target = event.target;
  if (
    !(target instanceof Element) ||
    !target.closest(
      'input, textarea, [contenteditable="true"], .selectable-text, code, pre',
    )
  ) {
    event.preventDefault();
  }
});

createRoot(document.getElementById("root")!).render(<App />);
