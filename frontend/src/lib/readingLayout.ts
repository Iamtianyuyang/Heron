export const CONNECTOR_RAIL_WIDTH = 24;
export const THEORY_TARGET_WIDTH = 400;
export const CODE_MIN_WIDTH = 480;
// Theory can yield up to 2% when the code minimum and connector rail fit.
export const THEORY_MIN_WIDTH = 392;
// Below this width a split would leave the code pane under its readable
// minimum, so the workspace shows one pane with a theory/code switch. Kept
// above the 960 desktop width the UI is judged at.
export const READING_SPLIT_MIN_WIDTH = 1024;
