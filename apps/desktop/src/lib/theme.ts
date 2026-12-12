export type Theme = "dark" | "light" | "system";

const key = "bandito.theme";
const systemLight = window.matchMedia("(prefers-color-scheme: light)");

function readTheme(): Theme {
  try {
    const value = localStorage.getItem(key);
    if (value === "system" || value === "light") return value;
  } catch {
    // Storage can be disabled in a private webview.
  }
  return "dark";
}

let preference = readTheme();

export function getTheme() {
  return preference;
}

function applyTheme() {
  const light =
    preference === "system" ? systemLight.matches : preference === "light";
  document.documentElement.dataset.theme = light ? "light" : "dark";
  document.querySelector('meta[name="theme-color"]')?.setAttribute(
    "content", light ? "#f6f4ef" : "#141416",
  );
}

function applyPreference() {
  systemLight.removeEventListener("change", applyTheme);
  if (preference === "system") systemLight.addEventListener("change", applyTheme);
  applyTheme();
}

export function setTheme(theme: Theme) {
  preference = theme;
  applyPreference();
  try {
    localStorage.setItem(key, theme);
  } catch {
    // Keep the in-memory choice for this window.
  }
}

// Run synchronously before the first React render, without persisting a default.
applyPreference();
if (import.meta.hot) {
  import.meta.hot.dispose(() => systemLight.removeEventListener("change", applyTheme));
}
