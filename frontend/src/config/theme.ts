const fontFamily =
  '"Public Sans", "Segoe UI", "Microsoft YaHei", "PingFang SC", sans-serif';

export const themeVariables: Record<string, string> = {
  "--heron-font": fontFamily,
  "--heron-primary": "#395c8c",
  "--heron-text": "#171a1c",
  "--heron-muted": "#5f6771",
  "--heron-faint": "#8a929a",
  "--heron-bg": "#f6f7f9",
  "--heron-surface": "#fcfbf8",
  "--heron-surface-muted": "#f1f3f6",
  "--heron-border": "#c9ced6",
  "--heron-border-strong": "#aeb5bf",
  "--heron-danger": "#b8342a",
  "--heron-danger-bg": "#f6eae8",
  "--heron-radius": "0px",
};

export const themeTokens = {
  colorPrimary: "#395c8c",
  colorText: "#171a1c",
  colorTextSecondary: "#5f6771",
  colorBgLayout: "#f6f7f9",
  colorBgContainer: "#fcfbf8",
  colorBorderSecondary: "#c9ced6",
  colorError: "#b8342a",
  borderRadius: 0,
  fontSize: 13,
  fontFamily,
};
