package io.github.pasquelin.localassistant;

/** How a request ended. */
public enum Outcome {
    DONE,
    STOPPED,
    /** The request needed more steps than the settings allow. */
    TOO_LONG
}
