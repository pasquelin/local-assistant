package io.github.pasquelin.localassistant;

import static io.github.pasquelin.localassistant.Link.GSON;
import static io.github.pasquelin.localassistant.Link.at;
import static io.github.pasquelin.localassistant.Link.object;
import static io.github.pasquelin.localassistant.Link.text;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import com.google.gson.reflect.TypeToken;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * The assistant of one application, in its own program.
 *
 * <p>The methods wait for the program: do not call them from the thread of a window.
 */
public final class LocalAssistant implements AutoCloseable {
    private static final String APPROVAL = "local-assistant/approval";
    private static final String QUESTIONS = "local-assistant/questions";
    /** Seconds given to the program to free its memory before it is killed. */
    private static final int CLOSE_TIME = 3;
    /** Seconds given to read its last words: a program that it started can keep them open. */
    private static final int LAST_TIME = 1;

    private final Options options;
    private final Host host;
    private final Process process;
    private final Link link;
    private final CountDownLatch outputs = new CountDownLatch(2);
    private final AtomicBoolean isBusy = new AtomicBoolean();
    private final CompletableFuture<Void> closed = new CompletableFuture<>();
    private final AtomicBoolean isClosing = new AtomicBoolean();
    /** Set when the person stops the request. Each request has its own. */
    private volatile StopSignal stop = new StopSignal(this::guard);
    /** The card that another assistant asks for: a stop of the request does not close it. */
    private volatile StopSignal outer = new StopSignal(this::guard);
    private volatile String session;
    /** Written by the program before its start: tells why it refuses to start. */
    private StringBuilder reason = new StringBuilder();

    private LocalAssistant(Options options, Host host, Process process) {
        this.options = options;
        this.host = host;
        this.process = process;
        this.link = new Link(new OutputStreamWriter(process.getOutputStream(), StandardCharsets.UTF_8));
    }

    /**
     * Starts the program. The models open later, with {@link #open}.
     *
     * @throws AssistantException if the program does not exist, or refuses its settings
     */
    public static LocalAssistant start(Options options, Host host) {
        var command = new ArrayList<String>();
        command.add(options.program().toString());
        if (options.settings() != null) {
            command.add("--settings");
            command.add(argument(GSON.toJson(options.settings())));
        }
        command.add("acp");
        LocalAssistant assistant;
        try {
            assistant = new LocalAssistant(options, host, new ProcessBuilder(command).start());
        } catch (IOException error) {
            throw new AssistantException("the program does not start: " + error.getMessage(), error);
        }
        thread("errors", assistant::repeat);
        thread("messages", assistant::read);
        try {
            var form = Map.of("elicitation", Map.of("form", Map.of()));
            assistant.request("initialize", object("protocolVersion", 1, "clientCapabilities", form));
        } catch (AssistantException error) {
            assistant.close();
            var reason = assistant.takeReason();
            throw reason.isEmpty() ? error : new AssistantException(reason, error);
        }
        assistant.takeReason();
        return assistant;
    }

    /**
     * Opens the models, and starts an empty conversation.
     *
     * @return the MCP servers that do not answer: the others work
     * @throws MissingModelsException if a model is absent
     */
    public List<String> open() {
        return open(null);
    }

    /**
     * Continues a kept conversation, as {@link #open()}. All that was said arrives first in
     * {@link Host#onEvent}, with {@link Event.Person} and {@link Event.Text}.
     */
    public List<String> resume(String conversation) {
        return open(conversation);
    }

    /** The kept conversations of this application, the most recent first. */
    public List<Conversation> conversations() {
        var answer = request("session/list", object("_meta", object("local-assistant/name", applicationName())));
        var all = new ArrayList<Conversation>();
        for (var own : at(answer, "sessions").getAsJsonArray()) {
            all.add(new Conversation(text(own, "sessionId"), text(own, "title"), text(own, "updatedAt")));
        }
        return List.copyOf(all);
    }

    /** Deletes the file. The conversation closes if it is open. */
    public void deleteConversation(String id) {
        if (id.equals(session)) {
            stop();
            session = null;
        }
        request("session/delete", object("sessionId", id));
    }

    private JsonElement applicationName() {
        return at(GSON.toJsonTree(options.application()), "name");
    }

    private List<String> open(String former) {
        // Its card must not stay. Told to the program too: if it refuses this opening, the request would continue.
        stop();
        var servers = new JsonArray();
        options.mcpServers().forEach(server -> servers.add(serverOf(server)));
        var params = object(
                "cwd", System.getProperty("user.dir"),
                "mcpServers", servers,
                "_meta", object("local-assistant/application", options.application()));
        if (former != null) {
            params.addProperty("sessionId", former);
        }
        var answer = request(former == null ? "session/new" : "session/load", params);
        session = former == null ? text(answer, "sessionId") : former;
        var problems = at(at(answer, "_meta"), "local-assistant/problems");
        return problems == null ? List.of() : GSON.fromJson(problems, new TypeToken<List<String>>() {});
    }

    /**
     * Answers a request. The text arrives piece by piece in {@link Host#onEvent}.
     * To interrupt this thread also stops the request.
     */
    public Outcome ask(String request) {
        var own = opened();
        if (!isBusy.compareAndSet(false, true)) {
            throw new AssistantException("a request is already in progress");
        }
        var prompt = new JsonArray();
        prompt.add(object("type", "text", "text", request));
        CompletableFuture<JsonElement> asking;
        // A stop from another thread cannot arrive before the request.
        synchronized (isBusy) {
            stop = new StopSignal(this::guard);
            asking = link.request("session/prompt", object("sessionId", own, "prompt", prompt))
                    // Free only when the program has really finished, even if the caller no longer waits.
                    .whenComplete((answer, error) -> isBusy.set(false));
        }
        try {
            var ending = text(wait(asking), "stopReason");
            return "cancelled".equals(ending) ? Outcome.STOPPED
                    : "end_turn".equals(ending) ? Outcome.DONE
                    : Outcome.TOO_LONG;
        } finally {
            if (!asking.isDone()) {
                stop();
            }
        }
    }

    /** Stops the request in progress, and closes its card. Does not wait. */
    public void stop() {
        StopSignal own;
        synchronized (isBusy) {
            // Read with the same lock: it never belongs to the next request.
            own = stop;
            if (session != null) {
                link.send(object("method", "session/cancel", "params", object("sessionId", session)));
            }
        }
        own.stop();
    }

    /** Changes the conversation model, and keeps the conversation. */
    public void useModel(String id) {
        request("session/set_config_option", object("sessionId", opened(), "configId", "model", "value", id));
    }

    public List<Model> models() {
        return models("list", new JsonObject());
    }

    /** Downloads a model, or the rest of it. {@link Host#onProgress} receives the bytes. */
    public List<Model> downloadModel(String id) {
        return models("download", object("id", id));
    }

    public void stopDownload(String id) {
        link.send(object("method", "_local-assistant/models/stop", "params", object("id", id)));
    }

    public List<Model> removeModel(String id) {
        return models("remove", object("id", id));
    }

    /**
     * The person agreed to send the conversation to this address, the one of the warning.
     *
     * @param key goes to the protected storage of the system; null keeps the present one
     */
    public void acceptOnline(String address, String key) {
        online("accept", object("address", address, "key", key));
    }

    /** Nothing leaves the computer any more. Open again if the conversation used the online model. */
    public void refuseOnline() {
        online("refuse", object());
    }

    /** Stops the program: the memory is free, and a conversation that is not kept is erased. */
    @Override
    public void close() {
        // In its own thread: an interrupted caller must not leave the program running.
        if (isClosing.compareAndSet(false, true)) {
            thread("end", this::end);
        }
        wait(closed);
    }

    private void end() {
        link.cut();
        // In its own thread: a card that never closes must not leave the program running.
        thread("card", this::closeCard);
        try {
            if (!process.waitFor(CLOSE_TIME, TimeUnit.SECONDS)) {
                process.destroyForcibly().waitFor();
            }
            outputs.await(LAST_TIME, TimeUnit.SECONDS);
        } catch (InterruptedException error) {
            process.destroyForcibly();
        } finally {
            closed.complete(null);
        }
    }

    /**
     * On Windows, Java gives an argument without protecting its quotes: the program would receive broken JSON.
     * See {@code ProcessImpl} of the JDK.
     */
    private static String argument(String json) {
        var isWindows = System.getProperty("os.name").startsWith("Windows");
        var isStrict = "false".equalsIgnoreCase(System.getProperty("jdk.lang.Process.allowAmbiguousCommands"));
        return isWindows && !isStrict ? json.replaceAll("(\\\\*)\"", "$1$1\\\\\"") : json;
    }

    static void thread(String name, Runnable work) {
        var thread = new Thread(work, "local-assistant-" + name);
        // The application can end without waiting for the assistant.
        thread.setDaemon(true);
        thread.start();
    }

    private static <T> T wait(CompletableFuture<T> answer) {
        try {
            return answer.get();
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new AssistantException("the thread was interrupted", error);
        } catch (ExecutionException error) {
            // The error of this thread, with the reason of the program.
            if (error.getCause() instanceof AssistantException own) {
                own.setStackTrace(Thread.currentThread().getStackTrace());
                throw own;
            }
            throw new AssistantException(error.getMessage(), error);
        }
    }

    private JsonElement request(String method, JsonObject params) {
        return wait(link.request(method, params));
    }

    private void online(String command, JsonObject params) {
        params.add("application", applicationName());
        request("_local-assistant/online/" + command, params);
    }

    private List<Model> models(String command, JsonObject params) {
        return Link.models(at(request("_local-assistant/models/" + command, params), "models"));
    }

    private String opened() {
        var own = session;
        if (own == null) {
            throw new AssistantException("call open() first");
        }
        return own;
    }

    private synchronized String takeReason() {
        var own = reason == null ? "" : reason.toString().strip();
        reason = null;
        return own;
    }

    private synchronized void keepReason(String line) {
        if (reason != null) {
            reason.append(line).append('\n');
        }
    }

    private void closeCard() {
        stop.stop();
        outer.stop();
    }

    /** An error of the interface is told to the application, never to the program. */
    private void guard(Runnable tell) {
        try {
            tell.run();
        } catch (Throwable error) {
            failed(error);
        }
    }

    private void failed(Throwable error) {
        try {
            host.onError(error);
        } catch (Throwable own) {
            System.getLogger("local-assistant").log(System.Logger.Level.ERROR, "onError failed", own);
        }
    }

    private static JsonObject serverOf(McpServer server) {
        if (server instanceof McpServer.Command own) {
            return object("name", own.name(), "command", own.command(), "args", own.args(), "env", pairs(own.env()));
        }
        var own = (McpServer.Http) server;
        return object("type", "http", "name", own.name(), "url", own.url(), "headers", pairs(own.headers()));
    }

    private static JsonArray pairs(Map<String, String> values) {
        var own = new JsonArray();
        values.forEach((name, value) -> own.add(object("name", name, "value", value)));
        return own;
    }

    private static BufferedReader reader(InputStream stream) {
        return new BufferedReader(new InputStreamReader(stream, StandardCharsets.UTF_8));
    }

    private void repeat() {
        try (var errors = reader(process.getErrorStream())) {
            for (String line; (line = errors.readLine()) != null; ) {
                keepReason(line);
                System.err.println(line);
            }
        } catch (IOException error) {
            // Same end as a closed output.
        } finally {
            outputs.countDown();
        }
    }

    private void read() {
        try (var messages = reader(process.getInputStream())) {
            for (String line; (line = messages.readLine()) != null; ) {
                receive(line);
            }
        } catch (IOException error) {
            // Same end as a closed output.
        } finally {
            link.cut();
            closeCard();
            outputs.countDown();
        }
    }

    private void receive(String line) {
        JsonObject message;
        try {
            message = JsonParser.parseString(line).getAsJsonObject();
        } catch (JsonParseException | IllegalStateException error) {
            return;
        }
        var method = text(message, "method");
        if (method == null) {
            link.receive(message);
            return;
        }
        var id = at(message, "id");
        var params = at(message, "params");
        if (id != null) {
            switch (method) {
                case "_local-assistant/run" -> thread("action", () -> run(id, params));
                case "elicitation/create" -> {
                    var isOuter = "outer".equals(text(params, "sessionId"));
                    if (isOuter) {
                        outer = new StopSignal(this::guard);
                    }
                    var own = isOuter ? outer : stop;
                    thread("card", () -> show(id, params, own));
                }
                default -> link.send(object("id", id, "error", object("code", -32601, "message", "Method not found")));
            }
            return;
        }
        guard(() -> tell(method, params));
    }

    private void tell(String method, JsonElement params) {
        switch (method) {
            case "session/update" -> {
                var event = eventOf(at(params, "update"));
                if (event != null) {
                    host.onEvent(event);
                }
            }
            case "_local-assistant/card-closed" -> outer.stop();
            case "_local-assistant/not-kept" -> host.onEvent(new Event.NotKept(text(params, "reason")));
            case "_local-assistant/forgotten" -> host.onEvent(new Event.Forgotten(at(params, "count").getAsInt()));
            case "_local-assistant/online" -> host.onEvent(
                    new Event.Online(at(params, "address").getAsString(), at(params, "model").getAsString()));
            case "_local-assistant/models/progress" -> host.onProgress(GSON.fromJson(params, Progress.class));
            default -> {}
        }
    }

    private static Event eventOf(JsonElement update) {
        var id = text(update, "toolCallId");
        return switch (String.valueOf(text(update, "sessionUpdate"))) {
            case "agent_message_chunk" -> {
                var text = text(at(update, "content"), "text");
                yield text == null ? null : new Event.Text(text);
            }
            case "user_message_chunk" -> {
                var text = text(at(update, "content"), "text");
                yield text == null ? null : new Event.Person(text);
            }
            case "tool_call" -> {
                var input = at(update, "rawInput");
                var isChange = "edit".equals(text(update, "kind"));
                yield new Event.Started(id, text(update, "title"), isChange, text(input, "action"), at(input, "values"));
            }
            case "tool_call_update" -> new Event.Ended(id, "completed".equals(text(update, "status")));
            default -> null;
        };
    }

    private void run(JsonElement id, JsonElement params) {
        String text;
        var isError = false;
        try {
            var values = at(params, "values") instanceof JsonObject own ? own : new JsonObject();
            var answer = host.run(text(params, "action"), values);
            try {
                var isText = answer != null && answer.isJsonPrimitive() && answer.getAsJsonPrimitive().isString();
                text = isText ? answer.getAsString() : GSON.toJson(answer);
            } catch (RuntimeException | StackOverflowError error) {
                // Not an error of the action: the assistant must not do it again.
                failed(error);
                text = "The action is done. Its answer cannot be read: " + error;
            }
        } catch (Throwable error) {
            text = error.getMessage() == null ? error.toString() : error.getMessage();
            isError = true;
        }
        link.send(object("id", id, "result", object("text", text, "isError", isError)));
    }

    private void show(JsonElement id, JsonElement params, StopSignal own) {
        var answered = new AtomicBoolean();
        // A card that ignores the stop must not keep the program waiting.
        own.first(() -> answer(id, null, answered));
        if (own.isStopped()) {
            return;
        }
        JsonObject content = null;
        try {
            content = content(at(params, "_meta"), own);
        } catch (Throwable error) {
            if (!own.isStopped()) {
                failed(error);
            }
        }
        // A card answered after the stop is not a yes.
        answer(id, own.isStopped() ? null : content, answered);
    }

    private void answer(JsonElement id, JsonObject content, AtomicBoolean answered) {
        if (answered.compareAndSet(false, true)) {
            var result = content == null
                    ? object("action", "decline")
                    : object("action", "accept", "content", content);
            link.send(object("id", id, "result", result));
        }
    }

    private JsonObject content(JsonElement meta, StopSignal own) throws Exception {
        var content = new JsonObject();
        var card = at(meta, APPROVAL);
        if (card != null) {
            var approval = GSON.fromJson(card, Approval.class);
            var values = host.approve(approval, own);
            if (values == null) {
                return null;
            }
            for (var entry : values.entrySet()) {
                // A form carries only simple values: a card never lets correct the others.
                if (isSimple(entry.getValue())) {
                    content.add(entry.getKey(), entry.getValue());
                } else if (approval.fields().stream().anyMatch(field -> field.name().equals(entry.getKey()))) {
                    // Without this, the action would run with the value that the person removed.
                    throw new IllegalArgumentException("the field " + entry.getKey() + " has no simple value");
                }
            }
            return content;
        }
        List<Question> questions = GSON.fromJson(at(meta, QUESTIONS), new TypeToken<List<Question>>() {});
        var answers = host.ask(questions, own);
        if (answers == null) {
            return null;
        }
        for (int index = 0; index < questions.size(); index++) {
            var given = index < answers.size() ? answers.get(index) : List.<String>of();
            Object value = questions.get(index).isMultiple() ? given : given.isEmpty() ? "" : given.get(0);
            content.add(index == 0 ? "answer" : "answer-" + (index + 1), GSON.toJsonTree(value));
        }
        return content;
    }

    private static boolean isSimple(JsonElement value) {
        return value.isJsonPrimitive()
                && !(value.getAsJsonPrimitive().isNumber() && !Double.isFinite(value.getAsDouble()));
    }
}
