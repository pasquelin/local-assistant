using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading.Channels;

namespace LocalAssistant;

/// <summary>JSON-RPC on the input and output of the program, one message per line.</summary>
internal sealed class Link
{
    private readonly Channel<string> _lines = Channel.CreateUnbounded<string>();
    private readonly Dictionary<long, TaskCompletionSource<JsonNode?>> _waiting = [];
    private readonly Lock _lock = new();
    private long _count;
    private bool _isCut;

    /// <param name="input">Input of the program. It closes when the link is cut.</param>
    public Link(StreamWriter input) => _ = WriteAsync(input);

    public static AssistantException Closed() => new("the assistant is closed, or its program stopped");

    /// <summary>Closes the input of the program, and refuses the requests that wait.</summary>
    public void Cut()
    {
        List<TaskCompletionSource<JsonNode?>> waiting;
        lock (_lock)
        {
            _isCut = true;
            waiting = [.. _waiting.Values];
            _waiting.Clear();
        }

        _lines.Writer.TryComplete();
        foreach (var answer in waiting)
        {
            answer.TrySetException(Closed());
        }
    }

    public void Notify(string method, JsonObject parameters) =>
        Send(new JsonObject { ["method"] = method, ["params"] = parameters });

    public void Answer(JsonNode id, JsonObject result) =>
        Send(new JsonObject { ["id"] = id.DeepClone(), ["result"] = result });

    public void Refuse(JsonNode id, int code, string message) =>
        Send(new JsonObject
        {
            ["id"] = id.DeepClone(),
            ["error"] = new JsonObject { ["code"] = code, ["message"] = message },
        });

    public Task<JsonNode?> RequestAsync(string method, JsonObject parameters)
    {
        var answer = new TaskCompletionSource<JsonNode?>(TaskCreationOptions.RunContinuationsAsynchronously);
        long id;
        lock (_lock)
        {
            if (_isCut)
            {
                return Task.FromException<JsonNode?>(Closed());
            }

            id = _count++;
            _waiting.Add(id, answer);
        }

        Send(new JsonObject { ["id"] = id, ["method"] = method, ["params"] = parameters });
        return answer.Task;
    }

    /// <summary>Gives the answer of the program to the request that waits for it.</summary>
    public void Receive(JsonObject message)
    {
        if (message["id"] is not JsonValue number || !number.TryGetValue(out long id))
        {
            return;
        }

        TaskCompletionSource<JsonNode?>? answer;
        lock (_lock)
        {
            _waiting.Remove(id, out answer);
        }

        if (message["error"] is JsonObject error)
        {
            answer?.TrySetException(ErrorOf(error));
        }
        else
        {
            answer?.TrySetResult(message["result"]);
        }
    }

    private static AssistantException ErrorOf(JsonObject error)
    {
        if (error["data"] is JsonObject data && data["missingModels"] is JsonArray models)
        {
            return new MissingModelsException(Wire.Read<List<Model>>(models));
        }

        var reason = error["data"]?.GetValueKind() == JsonValueKind.String ? error["data"] : error["message"];
        return new AssistantException(reason?.ToString() ?? "unknown error");
    }

    private void Send(JsonObject message)
    {
        message.Insert(0, "jsonrpc", "2.0");
        _lines.Writer.TryWrite(Wire.Line(message));
    }

    private async Task WriteAsync(StreamWriter input)
    {
        try
        {
            await using (input.ConfigureAwait(false))
            {
                await foreach (var line in _lines.Reader.ReadAllAsync().ConfigureAwait(false))
                {
                    await input.WriteAsync(line + "\n").ConfigureAwait(false);
                    await input.FlushAsync().ConfigureAwait(false);
                }
            }
        }
        catch (IOException)
        {
            // The program stopped: the requests that wait fail when its output ends.
        }
    }
}
