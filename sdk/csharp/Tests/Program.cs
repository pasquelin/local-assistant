// Plays each case of `sdk/conformity`: `cargo build -p local-assistant-replay` first. Needs no test library.
using System.Text.Json.Nodes;
using LocalAssistant;
using LocalAssistant.Tests;

var root = AppContext.BaseDirectory;
while (!Directory.Exists(Path.Combine(root, "sdk", "conformity")))
{
    root = Path.GetDirectoryName(root) ?? throw new DirectoryNotFoundException("sdk/conformity");
}

var suffix = OperatingSystem.IsWindows() ? ".exe" : "";
var program = Path.Combine(root, "target", "debug", "local-assistant-replay" + suffix);
var files = Directory.GetFiles(Path.Combine(root, "sdk", "conformity"), "*.json");
var reports = Directory.CreateTempSubdirectory("local-assistant-");
var failures = files.Length < 16 ? 1 : 0;
foreach (var file in files.Order())
{
    var player = new Player(JsonNode.Parse(await File.ReadAllTextAsync(file))!.AsObject());
    try
    {
        await player.PlayAsync(program, file, Path.Combine(reports.FullName, Path.GetFileName(file)))
            .WaitAsync(TimeSpan.FromSeconds(20));
    }
    catch (Exception error)
    {
        player.Problems.Enqueue(error.ToString());
    }

    Console.WriteLine($"{(player.Problems.IsEmpty ? "ok    " : "FAILED")} {Path.GetFileNameWithoutExtension(file)}");
    foreach (var problem in player.Problems)
    {
        failures++;
        Console.WriteLine($"  {problem}");
    }
}

void Check(string name, bool isRight)
{
    failures += isRight ? 0 : 1;
    Console.WriteLine($"{(isRight ? "ok    " : "FAILED")} {name}");
}

var library = """{"name":"L","actions":[{"id":"a","title":"A","operation":"write",DANGER}]}""";
Check("a-danger-with-a-wrong-name-is-refused", Throws(() => Application.Parse(library.Replace("DANGER", "\"dangr\":{}"))));
Check("a-missing-operation-is-refused", Throws(() => Application.Parse("""{"name":"L","actions":[{"id":"a","title":"A"}]}""")));
Check("the-whole-library-is-read", Application.Parse(File.ReadAllText(Path.Combine(root, "examples", "library", "application.json"))).Actions.Count == 18);
Check("a-missing-program-is-told", await AbsentAsync());

Check("a-blocked-window-can-close", await ClosedByWindowAsync());

reports.Delete(recursive: true);
return failures == 0 ? 0 : 1;

// The card waits for the window, and the window waits for the end.
async Task<bool> ClosedByWindowAsync()
{
    var file = files.First(own => own.EndsWith("close-during-card.json", StringComparison.Ordinal));
    var own = JsonNode.Parse(await File.ReadAllTextAsync(file))!;
    var settings = new JsonObject { ["replay"] = file, ["report"] = Path.Combine(reports.FullName, "window") };
    var host = new StuckCard();
    var options = new AssistantOptions(program, Application.Parse(own["application"]!.ToJsonString())) { Settings = settings };
    var assistant = await AssistantClient.StartAsync(options, host);
    await assistant.OpenAsync();
    var asking = assistant.AskAsync("Extend the loan of Dune by 10 days");
    await host.Shown.Task.WaitAsync(TimeSpan.FromSeconds(8));
    var isClosed = await Task.Run(() =>
    {
        SynchronizationContext.SetSynchronizationContext(new BlockedWindow());
        return assistant.CloseAsync().Wait(TimeSpan.FromSeconds(8));
    });
    host.Window.Set();
    await asking.ContinueWith(_ => { }, TaskScheduler.Default);
    return isClosed;
}

static bool Throws(Action action)
{
    try
    {
        action();
        return false;
    }
    catch (System.Text.Json.JsonException)
    {
        return true;
    }
}

static async Task<bool> AbsentAsync()
{
    try
    {
        await AssistantClient.StartAsync(new("/absent/local-assistant", new Application("L")), new Player([]));
        return false;
    }
    catch (AssistantException error)
    {
        return error.Message.Contains("does not start", StringComparison.Ordinal);
    }
}

/// <summary>The thread of a window that waits: what it receives never runs.</summary>
internal sealed class BlockedWindow : SynchronizationContext
{
    public override void Post(SendOrPostCallback d, object? state)
    {
    }
}

/// <summary>A card that closes only with its window.</summary>
internal sealed class StuckCard : IAssistantHost
{
    public TaskCompletionSource Shown { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);

    public ManualResetEventSlim Window { get; } = new();

    public Task<JsonNode?> RunAsync(string action, JsonObject values) => Task.FromResult<JsonNode?>(null);

    public async Task<JsonObject?> ApproveAsync(Approval approval, CancellationToken stopped)
    {
        stopped.Register(Window.Wait);
        Shown.SetResult();
        await Task.Delay(Timeout.Infinite, CancellationToken.None);
        return null;
    }

    public Task<IReadOnlyList<IReadOnlyList<string>>?> AskAsync(IReadOnlyList<Question> questions, CancellationToken stopped) =>
        Task.FromResult<IReadOnlyList<IReadOnlyList<string>>?>(null);
}
