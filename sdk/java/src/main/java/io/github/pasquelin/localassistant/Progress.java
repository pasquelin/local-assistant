package io.github.pasquelin.localassistant;

/** The bytes already present of a download. */
public record Progress(String id, long present, long bytes) {}
