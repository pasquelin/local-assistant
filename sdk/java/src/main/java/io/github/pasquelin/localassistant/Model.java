package io.github.pasquelin.localassistant;

import com.google.gson.annotations.SerializedName;

/**
 * A model that the assistant can use.
 *
 * @param online service that receives the conversation, null if the model is on the computer
 */
public record Model(
        String id,
        Role role,
        String name,
        String publisher,
        String license,
        long bytes,
        boolean isPresent,
        boolean isChosen,
        String online) {
    public enum Role {
        @SerializedName("conversation")
        CONVERSATION,
        @SerializedName("meaning")
        MEANING,
        @SerializedName("ranking")
        RANKING
    }
}
