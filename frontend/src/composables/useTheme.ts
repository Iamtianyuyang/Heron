import { ref } from "vue";

export type ThemeName = "paper" | "console";

const STORAGE_KEY = "heron.theme";
const THEME_EVENT = "heron-theme-change";

function isTheme(value: unknown): value is ThemeName {
  return value === "paper" || value === "console";
}

function initialTheme(): ThemeName {
  try {
    const requested = new URLSearchParams(window.location.search).get("theme");
    if (isTheme(requested)) {
      return requested;
    }
  } catch {
    // A blocked URL accessor should not stop the app from choosing a skin.
  }
  try {
    const stored = window.localStorage.getItem(STORAGE_KEY);
    if (isTheme(stored)) {
      return stored;
    }
  } catch {
    // Private windows can throw on storage access.
  }
  return "paper";
}

export const theme = ref<ThemeName>(initialTheme());

function syncUrl(name: ThemeName) {
  try {
    const url = new URL(window.location.href);
    url.searchParams.set("theme", name);
    window.history.replaceState(window.history.state, "", url);
  } catch {
    // Keep the in-memory theme even when history is unavailable.
  }
}

export function setTheme(name: ThemeName, persist = true) {
  theme.value = name;
  document.documentElement.dataset.theme = name;
  if (persist) {
    try {
      window.localStorage.setItem(STORAGE_KEY, name);
    } catch {
      // The selected theme still applies for this session.
    }
    syncUrl(name);
  }
  window.dispatchEvent(new CustomEvent(THEME_EVENT, { detail: name }));
}

export function toggleTheme() {
  setTheme(theme.value === "paper" ? "console" : "paper");
}

export function currentTheme(): ThemeName {
  const value = document.documentElement.dataset.theme;
  return isTheme(value) ? value : theme.value;
}

export function onThemeChange(listener: (name: ThemeName) => void): () => void {
  const handler = (event: Event) => {
    const detail = (event as CustomEvent<ThemeName>).detail;
    listener(isTheme(detail) ? detail : currentTheme());
  };
  window.addEventListener(THEME_EVENT, handler);
  return () => window.removeEventListener(THEME_EVENT, handler);
}

export function useTheme() {
  return { theme, setTheme, toggleTheme };
}

// Apply before the first component renders so no skin flash reaches the window.
setTheme(theme.value, false);
