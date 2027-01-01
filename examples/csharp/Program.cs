// The assistant of the fictional library, with the C# SDK, in a terminal.
using System.Text.Json.Nodes;
using LocalAssistant;

var program = Environment.GetEnvironmentVariable("LOCAL_ASSISTANT") ?? "target/release/local-assistant";
var settings = Environment.GetEnvironmentVariable("SETTINGS") is { } text ? JsonNode.Parse(text)!.AsObject() : null;
var options = new AssistantOptions(program, Library.Application()) { Settings = settings };
await using var assistant = await AssistantClient.StartAsync(options, new Desk());

Console.WriteLine("The models open…");
try
{
    await assistant.OpenAsync();
}
catch (MissingModelsException missing)
{
    // Nothing is downloaded without a yes.
    foreach (var model in missing.Models)
    {
        if (!Desk.Agrees($"Download {model.Name} ({model.Bytes / 1_000_000} MB, licence {model.License})?"))
        {
            return;
        }

        await assistant.DownloadModelAsync(model.Id);
        Console.WriteLine();
    }

    await assistant.OpenAsync();
}

while (Desk.Answer("\n>") is { } request)
{
    if (request.Trim().Length == 0)
    {
        continue;
    }

    try
    {
        await assistant.AskAsync(request);
    }
    catch (AssistantException error)
    {
        Console.Write(error.Message);
    }

    Console.WriteLine();
}

/// <summary>The SDK gives no interface: this example asks in the terminal, a window would show a card.</summary>
internal sealed class Desk : IAssistantHost
{
    private readonly Library _library = new();

    public static string? Answer(string question)
    {
        Console.Write(question + " ");
        return Console.ReadLine();
    }

    public static bool Agrees(string question) => Answer(question + " (yes/no)")?.Trim() == "yes";

    public Task<JsonNode?> RunAsync(string action, JsonObject values) =>
        Task.FromResult<JsonNode?>(_library.Run(action, values));

    public Task<JsonObject?> ApproveAsync(Approval approval, CancellationToken stopped)
    {
        Console.WriteLine($"\n{approval.Action} {approval.Effect}");
        foreach (var line in approval.Lines)
        {
            Console.WriteLine($"  {line.Label}: {line.Value}");
        }

        var values = new JsonObject();
        foreach (var field in approval.Fields)
        {
            Console.WriteLine($"  {field.Label}: {field.Value}");
            values[field.Name] = field.Value?.DeepClone();
        }

        return Task.FromResult(Agrees("Accept?") ? values : null);
    }

    public Task<IReadOnlyList<IReadOnlyList<string>>?> AskAsync(IReadOnlyList<Question> questions, CancellationToken stopped)
    {
        var answers = new List<IReadOnlyList<string>>();
        foreach (var own in questions)
        {
            Console.WriteLine("\n" + string.Join("\n  - ", own.Choices.Prepend(own.Text)));
            var given = Answer(own.IsMultiple ? "Your answers, with a comma between them:" : "Your answer:") ?? "";
            answers.Add(own.IsMultiple ? given.Split(',', StringSplitOptions.TrimEntries) : [given]);
        }

        return Task.FromResult<IReadOnlyList<IReadOnlyList<string>>?>(answers);
    }

    public void OnEvent(AssistantEvent update)
    {
        switch (update)
        {
            case AssistantEvent.Text text:
                Console.Write(text.Value);
                break;
            case AssistantEvent.Started started:
                Console.WriteLine($"… {started.Title}");
                break;
            case AssistantEvent.Ended { IsDone: false }:
                Console.WriteLine("  not done");
                break;
            case AssistantEvent.Forgotten forgotten:
                Console.WriteLine($"({forgotten.Count} old messages are forgotten)");
                break;
            case AssistantEvent.Online online:
                Console.WriteLine($"(online model: {online.Model}, {online.Address})");
                break;
        }
    }

    public void OnProgress(DownloadProgress progress) =>
        Console.Write($"\r{progress.Id}: {progress.Present * 100 / Math.Max(progress.Bytes, 1)} %");

    public void OnError(Exception problem) => Console.WriteLine($"\n{problem.Message}");
}
