package io.github.pasquelin.localassistant;

/**
 * A conversation that the person keeps on this computer.
 *
 * @param changed date and time, ISO 8601
 */
public record Conversation(String id, String title, String changed) {}
