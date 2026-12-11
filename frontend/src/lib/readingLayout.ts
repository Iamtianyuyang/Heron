export const CONNECTOR_RAIL_WIDTH = 24;
export const THEORY_TARGET_WIDTH = 400;
export const CODE_MIN_WIDTH = 480;
// Theory can yield up to 2% when the code minimum and connector rail fit.
export const THEORY_MIN_WIDTH = 392;
// Below this width a split cannot keep the code pane readable, so the
// workspace shows one pane with a theory/code switch. At 960 the navigation
// yields and both panes stay visible; focus mode is only a user choice.
export const READING_SPLIT_MIN_WIDTH = 896;
