export type ThemeMode = 'light' | 'dark' | 'system';
const key = 'termping-theme';
export function isTheme(value: unknown): value is ThemeMode {
  return value === 'light' || value === 'dark' || value === 'system';
}
export function readTheme(fallback: ThemeMode = 'system'): ThemeMode {
  try {
    const value = localStorage.getItem(key);
    if (isTheme(value)) return value;
  } catch {}
  return fallback;
}
export function applyTheme(mode: ThemeMode, systemDark: boolean) {
  const resolved = mode === 'system' ? (systemDark ? 'dark' : 'light') : mode;
  document.documentElement.dataset.theme = resolved;
  document.documentElement.style.colorScheme = resolved;
}
export function saveTheme(mode: ThemeMode) {
  try { localStorage.setItem(key, mode); } catch {}
}
