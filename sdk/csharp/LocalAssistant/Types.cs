using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace LocalAssistant;

/// <summary>The same text in each language.</summary>
public sealed record Translated(string En, string Fr);

/// <summary><c>Write</c> asks for the approval of the person.</summary>
public enum Operation
{
    Read,
    Write,
}

/// <summary>Always asks for approval, whatever the settings.</summary>
public sealed record Danger(string Effect, bool IsFinal = false);

/// <summary>What the assistant can do in the application.</summary>
public sealed record AssistantAction(string Id, string Title, Operation Operation)
{
    public string? About { get; init; }

    /// <summary>JSON Schema of the values.</summary>
    public JsonObject? Input { get; init; }

    public Danger? Danger { get; init; }
}

/// <summary>Words and sentences of the persons, for one action. They improve the search a lot.</summary>
public sealed record VocabularyEntry
{
    public string? Purpose { get; init; }

    public IReadOnlyList<string> Words { get; init; } = [];

    public IReadOnlyList<string> Phrases { get; init; } = [];
}

/// <summary>A type that the person names: the assistant finds it with this read action.</summary>
public sealed record NamedRecord(Translated Label, string Action, string Key);

/// <summary>A text in which the assistant finds an answer.</summary>
public sealed record Document(string Title, string Text);

/// <summary>The application, as the assistant knows it.</summary>
public sealed record Application(string Name)
{
    public Translated? Purpose { get; init; }

    public IReadOnlyList<AssistantAction> Actions { get; init; } = [];

    /// <summary>By language, then by identifier of the action.</summary>
    public IReadOnlyDictionary<string, IReadOnlyDictionary<string, VocabularyEntry>>? Vocabulary { get; init; }

    public IReadOnlyList<NamedRecord> Records { get; init; } = [];

    public IReadOnlyList<Document> Documents { get; init; } = [];

    /// <summary>Reads a JSON file. A field that is missing, or with a wrong name, is an error, never ignored.</summary>
    public static Application Parse(string json) => Wire.ReadStrict<Application>(json);
}

public sealed record Line(string Label, string Value);

/// <summary>A value that the person can correct.</summary>
public sealed record Field(string Name, string Label, JsonNode? Value, JsonObject Schema);

/// <summary>What the person reads before a change.</summary>
/// <param name="Id">Identifier of the action.</param>
/// <param name="Action">Name of the action.</param>
/// <param name="Effect">What the danger does.</param>
/// <param name="IsFinal">Nobody can undo it.</param>
/// <param name="IsRepeated">Already made once for the same request: only a person can want it again.</param>
/// <param name="Lines">Values to read.</param>
/// <param name="Fields">Values that the person can correct.</param>
public sealed record Approval(
    string Id,
    string Action,
    string Effect,
    bool IsFinal,
    bool IsRepeated,
    IReadOnlyList<Line> Lines,
    IReadOnlyList<Field> Fields);

/// <summary>Without choices, the person writes. With <c>IsMultiple</c>, they can take several choices.</summary>
public sealed record Question(
    [property: JsonPropertyName("question")] string Text,
    IReadOnlyList<string> Choices,
    bool IsMultiple);

public enum ModelRole
{
    Conversation,
    Meaning,
    Ranking,
}

/// <remarks>Online is the service that receives the conversation. Null: the model is on the computer.</remarks>
public sealed record Model(
    string Id,
    ModelRole Role,
    string Name,
    string Publisher,
    string License,
    long Bytes,
    bool IsPresent,
    bool IsChosen,
    string? Online = null);

/// <summary>What the person must know before they agree to use an online model.</summary>
/// <remarks>HasKey: a key is already in the protected storage of the system.</remarks>
public sealed record OnlineWarning(string Address, string Model, string Text, bool HasKey);

/// <summary>A conversation that the person keeps on this computer. Changed: date and time, ISO 8601.</summary>
public sealed record Conversation(string Id, string Title, string Changed);

/// <summary>The bytes already present of a download.</summary>
public sealed record DownloadProgress(string Id, long Present, long Bytes);

/// <summary>What occurs during a request.</summary>
public abstract record AssistantEvent
{
    private AssistantEvent()
    {
    }

    public sealed record Text(string Value) : AssistantEvent;

    public sealed record Started(string Id, string Title, bool IsChange, string? Action, JsonNode? Values) : AssistantEvent;

    public sealed record Ended(string Id, bool IsDone) : AssistantEvent;

    /// <summary>The memory was full: this number of old messages is forgotten. Tell the person.</summary>
    public sealed record Forgotten(int Count) : AssistantEvent;

    /// <summary>The last answer is not in the file of the conversation. Tell the person.</summary>
    public sealed record NotKept(string Reason) : AssistantEvent;

    /// <summary>A former request, while a kept conversation opens again.</summary>
    public sealed record Person(string Value) : AssistantEvent;

    /// <summary>The conversation leaves the computer for this request. Always show it.</summary>
    public sealed record Online(string Address, string Model) : AssistantEvent;
}

/// <summary>How a request ended.</summary>
public enum Outcome
{
    Done,
    Stopped,

    /// <summary>The request needed more steps than the settings allow.</summary>
    TooLong,
}

/// <summary>An MCP server used by the assistant.</summary>
public abstract record McpServer(string Name)
{
    /// <summary>A program that the assistant starts.</summary>
    public sealed record Command(string Name, string Program) : McpServer(Name)
    {
        public IReadOnlyList<string> Arguments { get; init; } = [];

        public IReadOnlyDictionary<string, string> Environment { get; init; } = new Dictionary<string, string>();
    }

    /// <summary>A service on the network.</summary>
    public sealed record Http(string Name, Uri Url) : McpServer(Name)
    {
        public IReadOnlyDictionary<string, string> Headers { get; init; } = new Dictionary<string, string>();
    }
}

/// <summary>The application, seen by the assistant.</summary>
/// <remarks>
/// The calls do not arrive on the thread of a window: go back to it first, for example with a Dispatcher.
/// When the person stops the request, the token of the card is cancelled: close its window there.
/// </remarks>
public interface IAssistantHost
{
    /// <summary>Executes an action with the rights of the person. An exception is told to the assistant.</summary>
    Task<JsonNode?> RunAsync(string action, JsonObject values);

    /// <summary>Shows the card. <c>null</c> refuses; the corrected values accept. An exception refuses.</summary>
    Task<JsonObject?> ApproveAsync(Approval approval, CancellationToken stopped);

    /// <summary>Asks the person, in one form. Gives the answers to each question, in the same order. <c>null</c> if they close it.</summary>
    Task<IReadOnlyList<IReadOnlyList<string>>?> AskAsync(IReadOnlyList<Question> questions, CancellationToken stopped);

    /// <summary>Must be fast: the next messages wait.</summary>
    void OnEvent(AssistantEvent update)
    {
    }

    /// <summary>Must be fast: the next messages wait.</summary>
    void OnProgress(DownloadProgress progress)
    {
    }

    /// <summary>Receives the exception of a card, a question or a display. The answer of the card is then no.</summary>
    void OnError(Exception problem)
    {
    }
}

/// <param name="Program">Path of the <c>local-assistant</c> program.</param>
/// <param name="Application">What the assistant can do.</param>
public sealed record AssistantOptions(string Program, Application Application)
{
    /// <summary>Settings of the application. <c>locked</c> prevents the person from changing some.</summary>
    public JsonObject? Settings { get; init; }

    public IReadOnlyList<McpServer> McpServers { get; init; } = [];
}

/// <summary>The reason given by the program, or the link that is closed.</summary>
public class AssistantException(string message, Exception? cause = null) : Exception(message, cause);

/// <summary>The models chosen in the settings are not on this computer: ask the person, then download.</summary>
public sealed class MissingModelsException(IReadOnlyList<Model> models)
    : AssistantException($"missing models: {string.Join(", ", models.Select(model => model.Id))}")
{
    public IReadOnlyList<Model> Models { get; } = models;
}

/// <summary>The person did not agree to use the online model: show them the text, then call AcceptOnlineAsync.</summary>
public sealed class OnlineNotAcceptedException(OnlineWarning warning)
    : AssistantException($"the online model is not accepted: {warning.Address}")
{
    public OnlineWarning Warning { get; } = warning;
}

/// <summary>The JSON of the protocol.</summary>
internal static class Wire
{
    /// <summary>Values of an action can be deep.</summary>
    public const int MaxDepth = 1000;

    /// <summary>A newer program can add fields to its messages: the SDK ignores them.</summary>
    private static readonly JsonSerializerOptions Options = Create(JsonUnmappedMemberHandling.Skip);

    private static readonly JsonSerializerOptions Strict = Create(JsonUnmappedMemberHandling.Disallow);

    private static JsonSerializerOptions Create(JsonUnmappedMemberHandling unknown) => new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        MaxDepth = MaxDepth,
        UnmappedMemberHandling = unknown,
        RespectRequiredConstructorParameters = true,
        RespectNullableAnnotations = true,
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase, allowIntegerValues: false) },
    };

    public static T ReadStrict<T>(string json) =>
        JsonSerializer.Deserialize<T>(json, Strict) ?? throw new JsonException($"no {typeof(T).Name}");

    public static T Read<T>(JsonNode? node) =>
        node.Deserialize<T>(Options) ?? throw new JsonException($"no {typeof(T).Name}");

    public static JsonNode? Write<T>(T value) => JsonSerializer.SerializeToNode(value, Options);

    public static string Line(JsonNode? node) => node?.ToJsonString(Options) ?? "null";
}
