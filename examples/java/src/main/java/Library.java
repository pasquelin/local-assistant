import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Locale;
import java.util.Set;
import java.util.function.Predicate;

/** Four actions are enough for an example. The Rust example executes all of them. */
final class Library {
    private static final Path FOLDER = Path.of("examples/library");
    private static final Set<String> ACTIONS = Set.of("list_books", "list_members", "list_loans", "extend_loan");

    private final JsonObject data = read("data.json");

    private static JsonObject read(String file) {
        try {
            return JsonParser.parseString(Files.readString(FOLDER.resolve(file))).getAsJsonObject();
        } catch (IOException error) {
            throw new IllegalStateException("run this example from the root of the repository", error);
        }
    }

    static JsonObject application() {
        var whole = read("application.json");
        var kept = new JsonArray();
        for (var action : whole.getAsJsonArray("actions")) {
            if (ACTIONS.contains(text(action, "id"))) {
                kept.add(action);
            }
        }
        whole.add("actions", kept);
        return whole;
    }

    JsonElement run(String action, JsonObject values) {
        return switch (action) {
            case "list_books" -> list("books", book -> has(text(book, "title") + " " + text(book, "author"), values));
            case "list_members" -> list("members", member -> has(text(member, "name"), values));
            case "list_loans" -> loans(values);
            case "extend_loan" -> extend(text(values, "loanId"), values.get("days").getAsInt());
            default -> throw new IllegalArgumentException(action + " does not exist");
        };
    }

    private static String text(JsonElement record, String name) {
        var own = record.getAsJsonObject().get(name);
        return own == null ? "" : own.getAsString();
    }

    private static boolean has(String text, JsonObject values) {
        return text.toLowerCase(Locale.ROOT).contains(text(values, "query").toLowerCase(Locale.ROOT));
    }

    private JsonArray list(String kind, Predicate<JsonElement> isKept) {
        var found = new JsonArray();
        for (var record : data.getAsJsonArray(kind)) {
            if (isKept.test(record)) {
                found.add(record.deepCopy());
            }
        }
        return found;
    }

    private JsonObject find(String kind, String id) {
        for (var record : data.getAsJsonArray(kind)) {
            if (text(record, "id").equals(id)) {
                return record.getAsJsonObject();
            }
        }
        throw new IllegalArgumentException(id + " does not exist");
    }

    private JsonArray loans(JsonObject values) {
        var member = text(values, "memberId");
        var book = text(values, "bookId");
        var isLate = values.has("late") && values.get("late").getAsBoolean();
        var found = list("loans", loan -> (member.isEmpty() || member.equals(text(loan, "memberId")))
                && (book.isEmpty() || book.equals(text(loan, "bookId")))
                && (!isLate || loan.getAsJsonObject().get("daysLeft").getAsInt() < 0));
        for (var loan : found) {
            var own = loan.getAsJsonObject();
            own.addProperty("book", text(find("books", text(loan, "bookId")), "title"));
            own.addProperty("member", text(find("members", text(loan, "memberId")), "name"));
        }
        return found;
    }

    private JsonObject extend(String id, int days) {
        var loan = find("loans", id);
        loan.addProperty("daysLeft", loan.get("daysLeft").getAsInt() + days);
        return loan;
    }
}
