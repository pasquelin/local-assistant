using System.Collections.Concurrent;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace LocalAssistant.Tests;

/// <summary>Plays one case: does its calls, and answers as it says.</summary>
internal sealed class Player(JsonObject own) : IAssistantHost
{
    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase) },
    };

    private readonly JsonArray _events = [];
    private readonly JsonArray _progress = [];
    private readonly Dictionary<string, int> _places = [];
    private int _errors;
    private AssistantClient? _assistant;

    /// <summary>An assertion inside a card is only a no for the assistant: kept for the end.</summary>
    public ConcurrentQueue<string> Problems { get; } = new();

    public async Task PlayAsync(string program, string file, string report)
    {
        var options = new AssistantOptions(program, Application.Parse(own["application"]!.ToJsonString()))
        {
            Settings = new JsonObject { ["replay"] = file, ["report"] = report },
            McpServers = [.. List("servers").Select(ServerOf)],
        };
        try
        {
            _assistant = await AssistantClient.StartAsync(options, this);
        }
        catch (AssistantException error)
        {
            Check(own["start"] is { } start && error.Message.Contains(start["fails"]!.ToString(), StringComparison.Ordinal), error.Message);
        }

        if (_assistant is not null)
        {
            Check(own["start"] is null, "the program started");
            foreach (var step in List("calls"))
            {
                await CallAsync(step);
            }

            await _assistant.CloseAsync();
        }

        foreach (var kind in new[] { "run", "approve", "ask" })
        {
            Check(_places.GetValueOrDefault(kind) == List(kind).Count(), $"{kind}: messages did not arrive");
        }

        if (own["events"] is { } events)
        {
            Same(_events, events);
        }

        Same(_progress, own["progress"] ?? new JsonArray());
        Check(_errors == List("approve").Concat(List("ask")).Count(step => step["fails"] is not null || step["isWrong"] is not null), $"{_errors} errors");
        var end = await File.ReadAllTextAsync(report);
        Check(end == "ok", end);
    }

    public Task<JsonNode?> RunAsync(string action, JsonObject values)
    {
        var step = Next("run");
        Same(new JsonArray(action, values.DeepClone()), new JsonArray(step["action"]!.DeepClone(), step["values"]!.DeepClone()));
        return step["fails"] is { } reason
            ? throw new InvalidOperationException(reason.ToString())
            : Task.FromResult(step["gives"]);
    }

    public async Task<JsonObject?> ApproveAsync(Approval approval, CancellationToken stopped)
    {
        var step = Next("approve");
        Same(Json(approval), step["card"]);
        return (await ReplyAsync(step, stopped))?.AsObject();
    }

    public async Task<IReadOnlyList<IReadOnlyList<string>>?> AskAsync(IReadOnlyList<Question> questions, CancellationToken stopped)
    {
        var step = Next("ask");
        Same(Json(questions), step["questions"]);
        return (await ReplyAsync(step, stopped)).Deserialize<List<List<string>>>();
    }

    public void OnEvent(AssistantEvent update)
    {
        var (type, content) = update switch
        {
            AssistantEvent.Text text => ("text", new JsonObject { ["text"] = text.Value }),
            AssistantEvent.NotKept own => ("notKept", Json(own)!.AsObject()),
            AssistantEvent.Person person => ("person", new JsonObject { ["text"] = person.Value }),
            AssistantEvent.Started started => ("started", Json(started)!.AsObject()),
            AssistantEvent.Ended ended => ("ended", Json(ended)!.AsObject()),
            AssistantEvent.Forgotten forgotten => ("forgotten", Json(forgotten)!.AsObject()),
            AssistantEvent.Online online => ("online", Json(online)!.AsObject()),
            _ => throw new NotSupportedException(),
        };
        if (content.ContainsKey("action") && content["action"] is null)
        {
            content.Remove("action");
        }

        content["type"] = type;
        _events.Add(content);
    }

    public void OnProgress(DownloadProgress progress) => _progress.Add(Json(progress));

    public void OnError(Exception problem) => Interlocked.Increment(ref _errors);

    private static JsonNode? Json<T>(T value) => JsonSerializer.SerializeToNode(value, Options);

    private static McpServer ServerOf(JsonNode server)
    {
        var name = server["name"]!.ToString();
        return server["command"] is { } command
            ? new McpServer.Command(name, command.ToString())
            {
                Arguments = server["args"].Deserialize<List<string>>()!,
                Environment = server["env"].Deserialize<Dictionary<string, string>>()!,
            }
            : new McpServer.Http(name, new Uri(server["url"]!.ToString()))
            {
                Headers = server["headers"].Deserialize<Dictionary<string, string>>()!,
            };
    }

    private IEnumerable<JsonNode> List(string kind) => own[kind] is JsonArray list ? list.Select(step => step!) : [];

    private JsonNode Next(string kind)
    {
        var place = _places.GetValueOrDefault(kind);
        _places[kind] = place + 1;
        return List(kind).ElementAt(place);
    }

    private async Task CallAsync(JsonNode step)
    {
        var assistant = _assistant!;
        var value = step["with"]?.ToString() ?? "";
        try
        {
            JsonNode? given = null;
            switch (step["call"]!.ToString())
            {
                case "open":
                    given = Json(await assistant.OpenAsync());
                    break;
                case "resume":
                    given = Json(await assistant.ResumeAsync(value));
                    break;
                case "conversations":
                    given = Json(await assistant.GetConversationsAsync());
                    break;
                case "deleteConversation":
                    await assistant.DeleteConversationAsync(value);
                    break;
                case "ask":
                    given = Json(await assistant.AskAsync(value));
                    break;
                case "stop":
                    assistant.Stop();
                    break;
                case "close":
                    await assistant.CloseAsync();
                    break;
                case "useModel":
                    await assistant.UseModelAsync(value);
                    break;
                case "models":
                    given = Models(await assistant.GetModelsAsync());
                    break;
                case "downloadModel":
                    given = Models(await assistant.DownloadModelAsync(value));
                    break;
                case "stopDownload":
                    assistant.StopDownload(value);
                    break;
                case "removeModel":
                    given = Models(await assistant.RemoveModelAsync(value));
                    break;
                case "acceptOnline":
                    await assistant.AcceptOnlineAsync(value, step["key"]?.ToString());
                    break;
                case "refuseOnline":
                    await assistant.RefuseOnlineAsync();
                    break;
                default:
                    Check(false, $"unknown call {step["call"]}");
                    break;
            }

            Check(step["fails"] is null && step["missing"] is null && step["online"] is null, $"{step["call"]}: must fail");
            Same(given, step["gives"]);
        }
        catch (MissingModelsException error)
        {
            Same(Json(error.Models.Select(model => model.Id)), step["missing"]);
        }
        catch (OnlineNotAcceptedException error)
        {
            Same(Json(error.Warning), step["online"]);
        }
        catch (AssistantException error)
        {
            Check(step["fails"] is { } reason && error.Message.Contains(reason.ToString(), StringComparison.Ordinal), $"{step["call"]}: {error.Message}");
        }
    }

    private async Task<JsonNode?> ReplyAsync(JsonNode step, CancellationToken stopped)
    {
        foreach (var call in step["during"]?.AsArray() ?? [])
        {
            await CallAsync(call!);
        }

        if (step["waits"] is not null)
        {
            await Task.Delay(TimeSpan.FromSeconds(5), stopped);
            Check(false, "the card stays open");
        }

        return step["fails"] is { } reason ? throw new InvalidOperationException(reason.ToString()) : step["gives"];
    }

    /// <summary>A model of the computer has no service: the program then writes no field.</summary>
    private static JsonNode? Models(IReadOnlyList<Model> models)
    {
        var all = Json(models);
        foreach (var model in all!.AsArray().Where(model => model!["online"] is null))
        {
            model!.AsObject().Remove("online");
        }

        return all;
    }

    private void Same(JsonNode? given, JsonNode? expected) =>
        Check(JsonNode.DeepEquals(given, expected), $"given {given?.ToJsonString()}, expected {expected?.ToJsonString()}");

    private void Check(bool isRight, string problem)
    {
        if (!isRight)
        {
            Problems.Enqueue(problem);
        }
    }
}
