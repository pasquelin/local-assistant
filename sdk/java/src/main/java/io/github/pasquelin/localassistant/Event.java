package io.github.pasquelin.localassistant;

import com.google.gson.JsonElement;

/** What occurs during a request. */
public sealed interface Event {
    record Text(String text) implements Event {}

    /** {@code action} is null for a tool of the assistant itself. */
    record Started(String id, String title, boolean isChange, String action, JsonElement values) implements Event {}

    record Ended(String id, boolean isDone) implements Event {}

    /** The memory was full: this number of old messages is forgotten. Tell the person. */
    record Forgotten(int count) implements Event {}

    /** The last answer is not in the file of the conversation. Tell the person. */
    record NotKept(String reason) implements Event {}

    /** A former request, while a kept conversation opens again. */
    record Person(String text) implements Event {}

    /** The conversation leaves the computer for this request. Always show it. */
    record Online(String address, String model) implements Event {}
}
