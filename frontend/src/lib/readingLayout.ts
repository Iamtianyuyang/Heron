export const CONNECTOR_RAIL_WIDTH = 24;
export const THEORY_TARGET_WIDTH = 400;
export const CODE_MIN_WIDTH = 480;
// Theory can yield up to 2% when the code minimum and connector rail fit.
export const THEORY_MIN_WIDTH = 392;
// Below this width a split cannot keep the code pane readable, so the
// workspace shows one pane with a theory/code switch. At 960 the navigation
// yields and both panes stay visible; focus mode is only a user choice.
export const READING_SPLIT_MIN_WIDTH = 896;
// The Agent sash may never take more than this share of the window, so the
// same window width produces the same layout after a restart.
export const AGENT_MAX_SHARE = 0.3;
export const AGENT_MAX_WIDTH = 420;

/** Width available to the two reading panes after the connector rail. */
export function readingContentWidth(availableWidth: number): number {
  return Math.max(0, availableWidth - CONNECTOR_RAIL_WIDTH);
}

/** Whether both reading panes fit at their hard minimums. */
export function canSplitReading(availableWidth: number): boolean {
  return (
    availableWidth > 0 &&
    readingContentWidth(availableWidth) >= THEORY_MIN_WIDTH + CODE_MIN_WIDTH
  );
}

/** Restored Agent width, normalized so a saved 420 cannot starve the reader. */
export function normalizedAgentWidth(preferred: number, availableWidth: number): number {
  if (availableWidth <= 0) {
    return preferred;
  }
  return Math.max(
    0,
    Math.min(AGENT_MAX_WIDTH, Math.floor(availableWidth * AGENT_MAX_SHARE)),
  );
}

/**
 * Theory share of the split content, keeping theory at its hard minimum and
 * code at its own minimum whenever a split is possible.
 */
export function theoryRatio(
  preferred: number,
  availableWidth: number,
): number {
  if (!canSplitReading(availableWidth)) {
    // Single column: the ratio is not used for a split.
    return preferred;
  }
  const content = readingContentWidth(availableWidth);
  const upper = 1 - CODE_MIN_WIDTH / content;
  const lower = Math.max(
    THEORY_MIN_WIDTH / content,
    Math.min(THEORY_TARGET_WIDTH / content, upper),
  );
  return Math.min(upper, Math.max(lower, preferred));
}
