using System.Text.Json.Nodes;
using LocalAssistant;

/// <summary>Four actions are enough for an example. The Rust example executes all of them.</summary>
internal sealed class Library
{
    private static readonly string[] Actions = ["list_books", "list_members", "list_loans", "extend_loan"];

    private readonly JsonObject _data = JsonNode.Parse(Read("data.json"))!.AsObject();

    public static Application Application()
    {
        var whole = LocalAssistant.Application.Parse(Read("application.json"));
        return whole with { Actions = [.. whole.Actions.Where(own => Actions.Contains(own.Id))] };
    }

    public JsonNode Run(string action, JsonObject values) => action switch
    {
        "list_books" => Search("books", values, "title", "author"),
        "list_members" => Search("members", values, "name"),
        "list_loans" => Loans(values),
        "extend_loan" => Extend(Text(values, "loanId"), values["days"]!.GetValue<int>()),
        _ => throw new InvalidOperationException($"{action} does not exist"),
    };

    private static string Read(string file) => File.ReadAllText(Path.Combine(AppContext.BaseDirectory, file));

    private static string Text(JsonNode record, string name) => record[name]?.ToString() ?? "";

    private static JsonArray List(IEnumerable<JsonNode> records) => new([.. records.Select(own => own.DeepClone())]);

    private IEnumerable<JsonNode> Records(string kind) => _data[kind]!.AsArray().Select(own => own!);

    private JsonNode Find(string kind, string id) =>
        Records(kind).FirstOrDefault(own => Text(own, "id") == id)
        ?? throw new InvalidOperationException($"{id} does not exist");

    private JsonArray Search(string kind, JsonObject values, params string[] names) =>
        List(Records(kind).Where(own => string.Join(' ', names.Select(name => Text(own, name)))
            .Contains(Text(values, "query"), StringComparison.OrdinalIgnoreCase)));

    private JsonArray Loans(JsonObject values)
    {
        var isLate = values["late"]?.GetValue<bool>() ?? false;
        var found = List(Records("loans")
            .Where(own => Text(values, "memberId") is var member && (member.Length == 0 || member == Text(own, "memberId")))
            .Where(own => Text(values, "bookId") is var book && (book.Length == 0 || book == Text(own, "bookId")))
            .Where(own => !isLate || own["daysLeft"]!.GetValue<int>() < 0));
        foreach (var loan in found)
        {
            loan!["book"] = Text(Find("books", Text(loan, "bookId")), "title");
            loan["member"] = Text(Find("members", Text(loan, "memberId")), "name");
        }

        return found;
    }

    private JsonNode Extend(string id, int days)
    {
        var loan = Find("loans", id);
        loan["daysLeft"] = loan["daysLeft"]!.GetValue<int>() + days;
        return loan;
    }
}
