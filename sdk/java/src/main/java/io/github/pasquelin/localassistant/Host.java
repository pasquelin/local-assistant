package io.github.pasquelin.localassistant;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.util.List;

/** The application, seen by the assistant. Each call arrives on a thread of the SDK. */
public interface Host {
    /** Executes an action with the rights of the person. An exception is told to the assistant. */
    JsonElement run(String action, JsonObject values) throws Exception;

    /**
     * Shows the card, and waits. Null refuses; the corrected values accept. An exception refuses.
     * When {@code stop} is set, the answer no longer counts: close the card.
     */
    JsonObject approve(Approval approval, StopSignal stop) throws Exception;

    /** Asks the person, in one form. Gives the answers to each question, in the same order. Null if they close it. */
    List<List<String>> ask(List<Question> questions, StopSignal stop) throws Exception;

    /** Must be fast: the next messages wait. Never call a method of the assistant that waits from here. */
    default void onEvent(Event event) {}

    /** Must be fast: the next messages wait. */
    default void onProgress(Progress progress) {}

    /** Receives the error of a card, a question or a display. The answer of the card is then no. */
    default void onError(Throwable error) {}
}
