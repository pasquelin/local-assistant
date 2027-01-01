package io.github.pasquelin.localassistant;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.stream.Stream;

/** Plays each case of {@code sdk/conformity}: {@code cargo build -p local-assistant-replay} first. */
class Conformity implements Host {
    private final JsonObject own;
    private final Map<String, Integer> places = new HashMap<>();
    private final JsonArray events = new JsonArray();
    private final JsonArray progress = new JsonArray();
    private final AtomicInteger errors = new AtomicInteger();
    /** An assertion inside a card is only a no for the assistant: kept for the end. */
    private final ConcurrentLinkedQueue<String> problems = new ConcurrentLinkedQueue<>();
    private volatile LocalAssistant assistant;

    private Conformity(JsonObject own) {
        this.own = own;
    }

    public static void main(String[] args) throws Exception {
        var root = Path.of(args[0]);
        var suffix = System.getProperty("os.name").startsWith("Windows") ? ".exe" : "";
        var program = root.resolve("target/debug/local-assistant-replay" + suffix);
        var reports = Files.createTempDirectory("local-assistant-");
        List<Path> files;
        try (var list = Files.list(root.resolve("sdk/conformity"))) {
            files = list.filter(file -> file.toString().endsWith(".json")).sorted().toList();
        }
        int failures = files.size() < 16 ? 1 : 0;
        for (var file : files) {
            var name = file.getFileName().toString();
            var player = new Conformity(JsonParser.parseString(Files.readString(file)).getAsJsonObject());
            var report = reports.resolve(name);
            var playing = new Thread(() -> player.play(program, file, report));
            playing.setDaemon(true);
            playing.start();
            playing.join(20_000);
            player.check(!playing.isAlive(), "no end");
            System.out.println((player.problems.isEmpty() ? "ok     " : "FAILED ") + name);
            player.problems.forEach(problem -> System.out.println("  " + problem));
            failures += player.problems.size();
            Files.deleteIfExists(report);
        }
        failures += closesAProgramThatNoLongerReads(program, reports) ? 0 : 1;
        failures += closesWithACardThatStays(program, root.resolve("sdk/conformity"), reports) ? 0 : 1;
        Files.delete(reports);
        try {
            LocalAssistant.start(new Options(Path.of("/absent/local-assistant"), new JsonObject()), new Conformity(new JsonObject()));
            failures++;
        } catch (AssistantException error) {
            failures += error.getMessage().contains("does not start") ? 0 : 1;
        }
        if (failures > 0) {
            throw new AssertionError(failures + " failures");
        }
    }

    /** The window of the card waits for the end of the assistant. */
    private static boolean closesWithACardThatStays(Path program, Path cases, Path reports) throws Exception {
        var file = cases.resolve("close-during-card.json");
        var own = JsonParser.parseString(Files.readString(file)).getAsJsonObject();
        var shown = new CountDownLatch(1);
        var never = new CountDownLatch(1);
        var host = new Conformity(new JsonObject()) {
            @Override
            public JsonObject approve(Approval approval, StopSignal stop) throws InterruptedException {
                stop.onStop(() -> {
                    try {
                        never.await();
                    } catch (InterruptedException error) {
                        Thread.currentThread().interrupt();
                    }
                });
                shown.countDown();
                never.await();
                return null;
            }
        };
        var report = reports.resolve("report");
        var settings = Link.object("replay", file.toString(), "report", report.toString());
        var assistant = LocalAssistant.start(
                new Options(program, own.getAsJsonObject("application"), settings, List.of()), host);
        assistant.open();
        var asking = new Thread(() -> {
            try {
                assistant.ask("Extend the loan of Dune by 10 days");
            } catch (AssistantException error) {
                // Expected: the assistant closes.
            }
        });
        asking.start();
        var isBlocked = isWriting();
        var closing = new Thread(assistant::close);
        closing.setDaemon(true);
        var isShown = shown.await(8, TimeUnit.SECONDS);
        closing.start();
        closing.join(8_000);
        var isClosed = isShown && !closing.isAlive();
        never.countDown();
        Files.deleteIfExists(report);
        return isClosed;
    }

    private static boolean closesAProgramThatNoLongerReads(Path program, Path reports) throws Exception {
        var file = reports.resolve("case");
        var report = reports.resolve("report");
        Files.writeString(file, """
                {"exchange":[
                  {"get":[{"id":"$a","method":"initialize"}]},
                  {"send":{"id":"$a","result":{}}},
                  "hang"
                ]}""");
        var settings = Link.object("replay", file.toString(), "report", report.toString());
        // Longer than what the system keeps between two programs.
        var application = Link.object("name", "L", "documents", "a".repeat(2_000_000));
        var assistant = LocalAssistant.start(
                new Options(program, application, settings, List.of()), new Conformity(new JsonObject()));
        var opening = new Thread(() -> {
            try {
                assistant.open();
            } catch (AssistantException error) {
                // Expected: the assistant closes.
            }
        });
        opening.start();
        var limit = System.nanoTime() + 20_000_000_000L;
        while (!isWriting() && System.nanoTime() < limit) Thread.sleep(20);
        var closing = new Thread(assistant::close);
        closing.setDaemon(true);
        closing.start();
        closing.join(8_000);
        opening.join(1_000);
        Files.delete(file);
        Files.deleteIfExists(report);
        var isRight = isBlocked && !closing.isAlive() && !opening.isAlive();
        System.out.println((isRight ? "ok     " : "FAILED ") + "closes-a-program-that-no-longer-reads");
        return isRight;
    }

    private void play(Path program, Path file, Path report) {
        try {
            var servers = new ArrayList<McpServer>();
            list("servers").forEach(server -> servers.add(Link.GSON.fromJson(
                    server, server.getAsJsonObject().has("command") ? McpServer.Command.class : McpServer.Http.class)));
            var settings = Link.object("replay", file.toString(), "report", report.toString());
            try {
                assistant = LocalAssistant.start(
                        new Options(program, own.getAsJsonObject("application"), settings, servers), this);
            } catch (AssistantException error) {
                var start = own.getAsJsonObject("start");
                check(start != null && error.getMessage().contains(start.get("fails").getAsString()), error.toString());
            }
            if (assistant != null) {
                check(!own.has("start"), "the program started");
                list("calls").forEach(step -> call(step.getAsJsonObject()));
                assistant.close();
            }
            for (var kind : List.of("run", "approve", "ask")) {
                check(places.getOrDefault(kind, 0) == list(kind).size(), kind + ": messages did not arrive");
            }
            if (own.has("events")) {
                same(events, own.get("events"));
            }
            same(progress, list("progress"));
            var cards = new JsonArray();
            cards.addAll(list("approve"));
            cards.addAll(list("ask"));
            var wrong = cards.asList().stream().map(JsonElement::getAsJsonObject)
                    .filter(step -> step.has("fails") || step.has("isWrong")).count();
            check(errors.get() == wrong, errors + " errors");
            var end = Files.readString(report);
            check(end.equals("ok"), end);
        } catch (IOException | RuntimeException error) {
            problems.add(error.toString());
        }
    }

    private JsonArray list(String kind) {
        return own.has(kind) ? own.getAsJsonArray(kind) : new JsonArray();
    }

    private synchronized JsonObject next(String kind) {
        var place = places.merge(kind, 1, Integer::sum) - 1;
        return list(kind).get(place).getAsJsonObject();
    }

    private void call(JsonObject step) {
        var value = step.has("with") ? step.get("with").getAsString() : "";
        var name = step.get("call").getAsString();
        try {
            Object given = switch (name) {
                case "open" -> assistant.open();
                case "ask" -> switch (assistant.ask(value)) {
                    case DONE -> "done";
                    case STOPPED -> "stopped";
                    case TOO_LONG -> "tooLong";
                };
                case "resume" -> assistant.resume(value);
                case "conversations" -> assistant.conversations();
                case "models" -> written(assistant.models());
                case "downloadModel" -> written(assistant.downloadModel(value));
                case "removeModel" -> written(assistant.removeModel(value));
                default -> {
                    switch (name) {
                        case "stop" -> assistant.stop();
                        case "deleteConversation" -> assistant.deleteConversation(value);
                        case "close" -> assistant.close();
                        case "useModel" -> assistant.useModel(value);
                        case "stopDownload" -> assistant.stopDownload(value);
                        case "acceptOnline" ->
                            assistant.acceptOnline(value, step.has("key") ? step.get("key").getAsString() : null);
                        case "refuseOnline" -> assistant.refuseOnline();
                        default -> problems.add("unknown call " + name);
                    }
                    yield null;
                }
            };
            check(!step.has("fails") && !step.has("missing") && !step.has("online"), name + ": must fail");
            same(Link.GSON.toJsonTree(given), step.get("gives"));
        } catch (MissingModelsException error) {
            same(Link.GSON.toJsonTree(error.models().stream().map(Model::id).toList()), step.get("missing"));
        } catch (OnlineNotAcceptedException error) {
            same(Link.GSON.toJsonTree(error.warning()), step.get("online"));
        } catch (AssistantException error) {
            check(step.has("fails") && error.getMessage().contains(step.get("fails").getAsString()), name + ": " + error);
        }
    }

    /** A model of the computer has no service: the program then writes no field. */
    private static JsonElement written(List<Model> models) {
        var all = Link.GSON.toJsonTree(models);
        for (var model : all.getAsJsonArray()) {
            if (model.getAsJsonObject().get("online").isJsonNull()) {
                model.getAsJsonObject().remove("online");
            }
        }
        return all;
    }

    private JsonElement reply(JsonObject step, StopSignal stop) throws InterruptedException {
        if (step.has("during")) {
            step.getAsJsonArray("during").forEach(call -> call(call.getAsJsonObject()));
        }
        if (step.has("waits")) {
            var closed = new CountDownLatch(1);
            stop.onStop(closed::countDown);
            check(closed.await(5, TimeUnit.SECONDS), "the card stays open");
        }
        if (step.has("fails")) {
            throw new IllegalStateException(step.get("fails").getAsString());
        }
        return step.has("gives") ? step.get("gives") : JsonNull.INSTANCE;
    }

    @Override
    public JsonElement run(String action, JsonObject values) {
        var step = next("run");
        same(new JsonPrimitive(action), step.get("action"));
        same(values, step.get("values"));
        if (step.has("fails")) {
            throw new IllegalStateException(step.get("fails").getAsString());
        }
        return step.get("gives");
    }

    @Override
    public JsonObject approve(Approval approval, StopSignal stop) throws InterruptedException {
        var step = next("approve");
        same(Link.GSON.toJsonTree(approval), step.get("card"));
        return reply(step, stop) instanceof JsonObject values ? values : null;
    }

    @Override
    public List<List<String>> ask(List<Question> questions, StopSignal stop) throws InterruptedException {
        var step = next("ask");
        same(Link.GSON.toJsonTree(questions), step.get("questions"));
        return Link.GSON.fromJson(reply(step, stop), new com.google.gson.reflect.TypeToken<List<List<String>>>() {});
    }

    @Override
    public void onEvent(Event event) {
        var given = Link.GSON.toJsonTree(event).getAsJsonObject();
        if (given.has("action") && given.get("action").isJsonNull()) {
            given.remove("action");
        }
        var name = event.getClass().getSimpleName();
        given.addProperty("type", Character.toLowerCase(name.charAt(0)) + name.substring(1));
        events.add(given);
    }

    @Override
    public void onProgress(Progress step) {
        progress.add(Link.GSON.toJsonTree(step));
    }

    @Override
    public void onError(Throwable error) {
        errors.incrementAndGet();
    }

    private void same(JsonElement given, JsonElement expected) {
        var wanted = expected == null ? JsonNull.INSTANCE : expected;
        check(Objects.equals(given, wanted), "given " + given + ", expected " + wanted);
    }

    private void check(boolean isRight, String problem) {
        if (!isRight) {
            problems.add(problem);
        }
    }

    private static boolean isWriting() {
        return Thread.getAllStackTraces().entrySet().stream()
                .filter(thread -> thread.getKey().getName().endsWith("writing"))
                .flatMap(thread -> Stream.of(thread.getValue()))
                .anyMatch(step -> step.getClassName().equals("java.io.FileOutputStream"));
    }
}
