package io.github.pasquelin.localassistant;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.reflect.TypeToken;
import java.io.IOException;
import java.io.Writer;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicLong;

/** JSON-RPC on the input and output of the program, one message per line. */
final class Link {
    static final Gson GSON = new GsonBuilder().disableHtmlEscaping().serializeNulls().create();

    private final Map<Long, CompletableFuture<JsonElement>> waiting = new ConcurrentHashMap<>();
    private final AtomicLong count = new AtomicLong();
    /** An empty line closes the input. */
    private final BlockingQueue<Optional<String>> lines = new LinkedBlockingQueue<>();
    private volatile boolean isCut;

    Link(Writer input) {
        // In its own thread: a program that no longer reads must not block a stop or the end.
        LocalAssistant.thread("writing", () -> write(input));
    }

    private void write(Writer input) {
        try (input) {
            for (Optional<String> line; (line = lines.take()).isPresent(); ) {
                input.write(line.get());
                input.flush();
            }
        } catch (IOException error) {
            // The program stopped: the requests that wait fail when its output ends.
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        }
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
        lines.add(Optional.empty());
        for (var id : waiting.keySet()) {
            var answer = waiting.remove(id);
            if (answer != null) {
                answer.completeExceptionally(AssistantException.closed());
            }
        }
    }

    void send(JsonObject message) {
        message.addProperty("jsonrpc", "2.0");
        lines.add(Optional.of(GSON.toJson(message) + "\n"));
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
        var data = at(error, "data");
        var missing = at(data, "missingModels");
        var online = at(data, "onlineModel");
        try {
            if (missing != null) {
                return new MissingModelsException(models(missing));
            }
            if (online != null) {
                return new OnlineNotAcceptedException(GSON.fromJson(online, OnlineWarning.class));
            }
        } catch (JsonParseException unknown) {
            // A newer program: the request must still end.
            return new AssistantException(data.toString(), unknown);
        }
        var reason = text(error, "data");
        return new AssistantException(reason != null ? reason : text(error, "message"));
    }
}
