package io.github.pasquelin.localassistant;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.util.List;

/**
 * What the person reads before a change.
 *
 * @param id identifier of the action
 * @param action name of the action
 * @param effect what the danger does
 * @param isFinal nobody can undo it
 * @param isRepeated already made once for the same request: only a person can want it again
 * @param lines values to read
 * @param fields values that the person can correct
 */
public record Approval(
        String id,
        String action,
        String effect,
        boolean isFinal,
        boolean isRepeated,
        List<Line> lines,
        List<Field> fields) {
    public record Line(String label, String value) {}

    public record Field(String name, String label, JsonElement value, JsonObject schema) {}
}
