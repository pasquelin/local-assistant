package io.github.pasquelin.localassistant;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.reflect.TypeToken;
import java.io.IOException;
import java.io.Writer;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

/** JSON-RPC on the input and output of the program, one message per line. */
final class Link {
    static final Gson GSON = new GsonBuilder().disableHtmlEscaping().serializeNulls().create();

    private final Map<Long, CompletableFuture<JsonElement>> waiting = new ConcurrentHashMap<>();
    private final AtomicLong count = new AtomicLong();
    private final Writer input;
    private volatile boolean isCut;

    Link(Writer input) {
        this.input = input;
    }

    static JsonObject object(Object... pairs) {
        var own = new JsonObject();
        for (int index = 0; index < pairs.length; index += 2) {
            own.add((String) pairs[index], GSON.toJsonTree(pairs[index + 1]));
        }
        return own;
    }

    /** The value, or null if the message does not have it. */
    static JsonElement at(JsonElement message, String name) {
        var own = message instanceof JsonObject object ? object.get(name) : null;
        return own == null || own.isJsonNull() ? null : own;
    }

    static String text(JsonElement message, String name) {
        var own = at(message, name);
        return own != null && own.isJsonPrimitive() ? own.getAsString() : null;
    }

    /** Closes the input of the program, and refuses the requests that wait. */
    void cut() {
        isCut = true;
        try {
            input.close();
        } catch (IOException error) {
            // The program already stopped.
        }
        for (var id : waiting.keySet()) {
            var answer = waiting.remove(id);
            if (answer != null) {
                answer.completeExceptionally(AssistantException.closed());
            }
        }
    }

    void send(JsonObject message) {
        message.addProperty("jsonrpc", "2.0");
        try {
            synchronized (input) {
                input.write(GSON.toJson(message) + "\n");
                input.flush();
            }
        } catch (IOException error) {
            // The program stopped: the requests that wait fail when its output ends.
        }
    }

    CompletableFuture<JsonElement> request(String method, JsonObject params) {
        var id = count.getAndIncrement();
        var answer = new CompletableFuture<JsonElement>();
        waiting.put(id, answer);
        send(object("id", id, "method", method, "params", params));
        // A link cut at the same time does not see this request.
        if (isCut && waiting.remove(id) != null) {
            answer.completeExceptionally(AssistantException.closed());
        }
        return answer;
    }

    /** Gives the answer of the program to the request that waits for it. */
    void receive(JsonObject message) {
        var id = at(message, "id");
        var isNumber = id != null && id.isJsonPrimitive() && id.getAsJsonPrimitive().isNumber();
        var answer = isNumber ? waiting.remove(id.getAsLong()) : null;
        if (answer == null) {
            return;
        }
        var error = at(message, "error");
        if (error == null) {
            answer.complete(message.get("result"));
        } else {
            answer.completeExceptionally(errorOf(error));
        }
    }

    static List<Model> models(JsonElement models) {
        return GSON.fromJson(models, new TypeToken<List<Model>>() {});
    }

    private static AssistantException errorOf(JsonElement error) {
        var missing = at(at(error, "data"), "missingModels");
        if (missing != null) {
            return new MissingModelsException(models(missing));
        }
        var reason = text(error, "data");
        return new AssistantException(reason != null ? reason : text(error, "message"));
    }
}
