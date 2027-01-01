import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import io.github.pasquelin.localassistant.Approval;
import io.github.pasquelin.localassistant.AssistantException;
import io.github.pasquelin.localassistant.Event;
import io.github.pasquelin.localassistant.Host;
import io.github.pasquelin.localassistant.LocalAssistant;
import io.github.pasquelin.localassistant.MissingModelsException;
import io.github.pasquelin.localassistant.Options;
import io.github.pasquelin.localassistant.Progress;
import io.github.pasquelin.localassistant.Question;
import io.github.pasquelin.localassistant.StopSignal;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.UncheckedIOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * The assistant of the fictional library, with the Java SDK.
 * The SDK gives no interface: this example asks in the terminal, a window would show a card.
 */
final class Example implements Host {
    private static final BufferedReader PERSON = new BufferedReader(new InputStreamReader(System.in));

    private final Library library = new Library();

    public static void main(String[] args) {
        var program = System.getenv().getOrDefault("LOCAL_ASSISTANT", "target/release/local-assistant");
        var settings = JsonParser.parseString(System.getenv().getOrDefault("SETTINGS", "{}")).getAsJsonObject();
        var options = new Options(Path.of(program).toAbsolutePath(), Library.application(), settings, List.of());
        try (var assistant = LocalAssistant.start(options, new Example())) {
            System.out.println("The models open…");
            if (open(assistant)) {
                talk(assistant);
            }
        }
    }

    private static boolean open(LocalAssistant assistant) {
        try {
            assistant.open();
        } catch (MissingModelsException missing) {
            // Nothing is downloaded without a yes.
            for (var model : missing.models()) {
                var size = model.bytes() / 1_000_000 + " MB, licence " + model.license();
                if (!agrees("Download " + model.name() + " (" + size + ")?")) {
                    return false;
                }
                assistant.downloadModel(model.id());
                System.out.println();
            }
            assistant.open();
        }
        return true;
    }

    private static void talk(LocalAssistant assistant) {
        for (String request; (request = answer("\n>")) != null; ) {
            if (request.isBlank()) {
                continue;
            }
            try {
                assistant.ask(request);
            } catch (AssistantException error) {
                System.out.print(error.getMessage());
            }
            System.out.println();
        }
    }

    private static String answer(String question) {
        System.out.print(question + " ");
        System.out.flush();
        try {
            return PERSON.readLine();
        } catch (IOException error) {
            throw new UncheckedIOException(error);
        }
    }

    private static boolean agrees(String question) {
        return "yes".equals(answer(question + " (yes/no)"));
    }

    @Override
    public JsonElement run(String action, JsonObject values) {
        return library.run(action, values);
    }

    @Override
    public JsonObject approve(Approval approval, StopSignal stop) {
        System.out.println("\n" + approval.action() + " " + approval.effect());
        approval.lines().forEach(line -> System.out.println("  " + line.label() + ": " + line.value()));
        var values = new JsonObject();
        for (var field : approval.fields()) {
            System.out.println("  " + field.label() + ": " + field.value());
            values.add(field.name(), field.value());
        }
        return agrees("Accept?") ? values : null;
    }

    @Override
    public List<List<String>> ask(List<Question> questions, StopSignal stop) {
        var answers = new ArrayList<List<String>>();
        for (var own : questions) {
            System.out.println("\n" + own.question());
            own.choices().forEach(choice -> System.out.println("  - " + choice));
            var given = answer(own.isMultiple() ? "Your answers, with a comma between them:" : "Your answer:");
            if (given == null) {
                return null;
            }
            answers.add(own.isMultiple() ? Arrays.stream(given.split(",")).map(String::strip).toList() : List.of(given));
        }
        return answers;
    }

    @Override
    public void onEvent(Event event) {
        if (event instanceof Event.Text own) {
            System.out.print(own.text());
            System.out.flush();
        } else if (event instanceof Event.Started own) {
            System.out.println("… " + own.title());
        } else if (event instanceof Event.Ended own && !own.isDone()) {
            System.out.println("  not done");
        } else if (event instanceof Event.Forgotten own) {
            System.out.println("(" + own.count() + " old messages are forgotten)");
        } else if (event instanceof Event.Online own) {
            System.out.println("(online model: " + own.model() + ", " + own.address() + ")");
        }
    }

    @Override
    public void onProgress(Progress progress) {
        System.out.print("\r" + progress.id() + ": " + progress.present() * 100 / Math.max(progress.bytes(), 1) + " %");
    }

    @Override
    public void onError(Throwable error) {
        System.out.println("\n" + error);
    }
}
