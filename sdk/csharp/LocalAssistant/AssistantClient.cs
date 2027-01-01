using System.ComponentModel;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace LocalAssistant;

/// <summary>The assistant of one application, in its own program.</summary>
public sealed class AssistantClient : IAsyncDisposable
{
    private const string ApprovalKey = "local-assistant/approval";
    private const string QuestionsKey = "local-assistant/questions";

    /// <summary>Time given to the program to free its memory before it is killed.</summary>
    private static readonly TimeSpan CloseTime = TimeSpan.FromSeconds(3);

    /// <summary>Time given to read its last words: a program that it started can keep them open.</summary>
    private static readonly TimeSpan LastTime = TimeSpan.FromSeconds(1);

    private readonly AssistantOptions _options;
    private readonly IAssistantHost _host;
    private readonly Process _process;
    private readonly Link _link;
    private readonly Task _reading;
    private readonly Task _errors;
    private readonly Lock _lock = new();

    /// <summary>Written by the program before its start: tells why it refuses to start.</summary>
    private StringBuilder? _reason = new();

    /// <summary>Cancelled when the person stops the request. Each request has its own.</summary>
    private CancellationTokenSource _stopped = new();

    // The card that another assistant asks for: a stop of the request does not close it.
    private CancellationTokenSource _outer = new();
    private string? _session;
    private bool _isBusy;
    private Task? _closing;

    private AssistantClient(AssistantOptions options, IAssistantHost host, Process process)
    {
        _options = options;
        _host = host;
        _process = process;
        _link = new Link(process.StandardInput);
        _errors = RepeatAsync();
        _reading = ReadAsync();
    }

    /// <summary>Starts the program. The models open later, with <see cref="OpenAsync"/>.</summary>
    /// <exception cref="AssistantException">The program does not exist, or refuses its settings.</exception>
    public static async Task<AssistantClient> StartAsync(AssistantOptions options, IAssistantHost host)
    {
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(host);
        var utf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        var start = new ProcessStartInfo(options.Program)
        {
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardInputEncoding = utf8,
            StandardOutputEncoding = utf8,
            StandardErrorEncoding = utf8,
        };
        if (options.Settings is { } settings)
        {
            start.ArgumentList.Add("--settings");
            start.ArgumentList.Add(Wire.Line(settings));
        }

        start.ArgumentList.Add("acp");
        Process process;
        try
        {
            process = Process.Start(start) ?? throw Link.Closed();
        }
        catch (Win32Exception error)
        {
            throw new AssistantException($"the program does not start: {error.Message}", error);
        }

        var client = new AssistantClient(options, host, process);
        try
        {
            var form = new JsonObject { ["elicitation"] = new JsonObject { ["form"] = new JsonObject() } };
            var hello = new JsonObject { ["protocolVersion"] = 1, ["clientCapabilities"] = form };
            await client._link.RequestAsync("initialize", hello).ConfigureAwait(false);
        }
        catch (AssistantException error)
        {
            await client.CloseAsync().ConfigureAwait(false);
            var reason = client.TakeReason();
            throw reason.Length > 0 ? new AssistantException(reason, error) : error;
        }

        client.TakeReason();
        return client;
    }

    /// <summary>Opens the models, and starts an empty conversation.</summary>
    /// <returns>The MCP servers that do not answer: the others work.</returns>
    /// <exception cref="MissingModelsException">A model is absent.</exception>
    public Task<IReadOnlyList<string>> OpenAsync() => StartAsync(null);

    /// <summary>Continues a kept conversation, as <see cref="OpenAsync"/>.</summary>
    /// <remarks>All that was said arrives first in <see cref="IAssistantHost.OnEvent"/>, with Person and Text.</remarks>
    public Task<IReadOnlyList<string>> ResumeAsync(string conversation) => StartAsync(conversation);

    /// <summary>The kept conversations of this application, the most recent first.</summary>
    public async Task<IReadOnlyList<Conversation>> GetConversationsAsync()
    {
        var name = new JsonObject { ["local-assistant/name"] = _options.Application.Name };
        var answer = await _link.RequestAsync("session/list", new() { ["_meta"] = name }).ConfigureAwait(false);
        var all = answer?["sessions"]?.AsArray() ?? [];
        return [.. all.Select(own => new Conversation(Word(own, "sessionId"), Word(own, "title"), Word(own, "updatedAt")))];

        static string Word(JsonNode? own, string name) => own?[name]?.ToString() ?? "";
    }

    /// <summary>Deletes the file. The conversation closes if it is open.</summary>
    public Task DeleteConversationAsync(string id)
    {
        bool isOpen;
        lock (_lock)
        {
            isOpen = _session == id;
        }

        if (isOpen)
        {
            Stop();
            lock (_lock)
            {
                _session = _session == id ? null : _session;
            }
        }

        return _link.RequestAsync("session/delete", new() { ["sessionId"] = id });
    }

    private async Task<IReadOnlyList<string>> StartAsync(string? former)
    {
        // Its card must not stay. Told to the program too: if it refuses this opening, the request would continue.
        Stop();
        var request = new JsonObject
        {
            ["cwd"] = Environment.CurrentDirectory,
            ["mcpServers"] = new JsonArray([.. _options.McpServers.Select(ServerOf)]),
            ["_meta"] = new JsonObject { ["local-assistant/application"] = Wire.Write(_options.Application) },
        };
        if (former is not null)
        {
            request["sessionId"] = former;
        }

        var method = former is null ? "session/new" : "session/load";
        var answer = await _link.RequestAsync(method, request).ConfigureAwait(false);
        lock (_lock)
        {
            _session = former ?? answer?["sessionId"]?.GetValue<string>();
        }

        return answer?["_meta"]?["local-assistant/problems"] is JsonArray problems
            ? Wire.Read<List<string>>(problems)
            : [];
    }

    /// <summary>Answers a request. The text arrives piece by piece in <see cref="IAssistantHost.OnEvent"/>.</summary>
    /// <param name="request">What the person wants.</param>
    /// <param name="stop">Stops the request, as <see cref="Stop"/>.</param>
    public async Task<Outcome> AskAsync(string request, CancellationToken stop = default)
    {
        Task<JsonNode?> asking;
        lock (_lock)
        {
            var session = Opened();
            if (_isBusy)
            {
                throw new AssistantException("a request is already in progress");
            }

            _isBusy = true;
            _stopped = new CancellationTokenSource();
            // Sent with the lock: a stop from another thread cannot arrive first.
            asking = _link.RequestAsync("session/prompt", new JsonObject
            {
                ["sessionId"] = session,
                ["prompt"] = new JsonArray(new JsonObject { ["type"] = "text", ["text"] = request }),
            }, Free);
        }

        using var registration = stop.Register(Stop);
        var answer = await asking.ConfigureAwait(false);
        return answer?["stopReason"]?.GetValue<string>() switch
        {
            "cancelled" => Outcome.Stopped,
            "end_turn" => Outcome.Done,
            _ => Outcome.TooLong,
        };
    }

    /// <summary>Stops the request in progress, and closes its card.</summary>
    public void Stop()
    {
        CancellationTokenSource stopped;
        lock (_lock)
        {
            // Read with the same lock: it never belongs to the next request.
            stopped = _stopped;
            if (_session is { } session)
            {
                _link.Notify("session/cancel", new JsonObject { ["sessionId"] = session });
            }
        }

        Guard(stopped.Cancel);
    }

    /// <summary>Changes the conversation model, and keeps the conversation.</summary>
    public Task UseModelAsync(string id)
    {
        string session;
        lock (_lock)
        {
            session = Opened();
        }

        var parameters = new JsonObject { ["sessionId"] = session, ["configId"] = "model", ["value"] = id };
        return _link.RequestAsync("session/set_config_option", parameters);
    }

    public Task<IReadOnlyList<Model>> GetModelsAsync() => ModelsAsync("list", []);

    /// <summary>Downloads a model, or the rest of it. <see cref="IAssistantHost.OnProgress"/> receives the bytes.</summary>
    public Task<IReadOnlyList<Model>> DownloadModelAsync(string id) => ModelsAsync("download", new() { ["id"] = id });

    public void StopDownload(string id) => _link.Notify("_local-assistant/models/stop", new() { ["id"] = id });

    public Task<IReadOnlyList<Model>> RemoveModelAsync(string id) => ModelsAsync("remove", new() { ["id"] = id });

    /// <summary>The person agreed to send the conversation to this address, the one of the warning.</summary>
    /// <remarks>The key goes to the protected storage of the system. Without a key, the present one stays.</remarks>
    public Task AcceptOnlineAsync(string address, string? key = null) =>
        OnlineAsync("accept", new() { ["address"] = address, ["key"] = key });

    /// <summary>Nothing leaves the computer any more. Open again if the conversation used the online model.</summary>
    public Task RefuseOnlineAsync() => OnlineAsync("refuse", []);

    /// <summary>Stops the program: the memory is free, and a conversation that is not kept is erased.</summary>
    public Task CloseAsync()
    {
        lock (_lock)
        {
            // On another thread: the thread of a window can wait for the end.
            return _closing ??= Task.Run(EndAsync);
        }
    }

    public async ValueTask DisposeAsync() => await CloseAsync().ConfigureAwait(false);

    private static JsonObject ServerOf(McpServer server)
    {
        static JsonArray Pairs(IReadOnlyDictionary<string, string> values) =>
            new([.. values.Select(pair => new JsonObject { ["name"] = pair.Key, ["value"] = pair.Value })]);

        return server switch
        {
            McpServer.Command own => new JsonObject
            {
                ["name"] = own.Name,
                ["command"] = own.Program,
                ["args"] = Wire.Write(own.Arguments),
                ["env"] = Pairs(own.Environment),
            },
            McpServer.Http own => new JsonObject
            {
                ["type"] = "http",
                ["name"] = own.Name,
                ["url"] = own.Url.OriginalString,
                ["headers"] = Pairs(own.Headers),
            },
            _ => throw new NotSupportedException(server.GetType().Name),
        };
    }

    private static AssistantEvent? EventOf(JsonNode? update)
    {
        var id = update?["toolCallId"]?.ToString() ?? "";
        switch (update?["sessionUpdate"]?.ToString())
        {
            case "agent_message_chunk":
                return update["content"]?["text"] is { } text ? new AssistantEvent.Text(text.ToString()) : null;
            case "user_message_chunk":
                return update["content"]?["text"] is { } request ? new AssistantEvent.Person(request.ToString()) : null;
            case "tool_call":
                var input = update["rawInput"] as JsonObject;
                return new AssistantEvent.Started(
                    id,
                    update["title"]?.ToString() ?? "",
                    update["kind"]?.ToString() == "edit",
                    input?["action"]?.ToString(),
                    input?["values"]?.DeepClone());
            case "tool_call_update":
                return new AssistantEvent.Ended(id, update["status"]?.ToString() == "completed");
            default:
                return null;
        }
    }

    private static bool IsSimple(JsonNode? value) => value?.GetValueKind()
        is JsonValueKind.String or JsonValueKind.Number or JsonValueKind.True or JsonValueKind.False;

    private Task<JsonNode?> OnlineAsync(string command, JsonObject parameters)
    {
        parameters["application"] = _options.Application.Name;
        return _link.RequestAsync($"_local-assistant/online/{command}", parameters);
    }

    private async Task<IReadOnlyList<Model>> ModelsAsync(string command, JsonObject parameters)
    {
        var answer = await _link.RequestAsync($"_local-assistant/models/{command}", parameters).ConfigureAwait(false);
        return Wire.Read<List<Model>>(answer?["models"]);
    }

    private string Opened() => _session ?? throw new AssistantException("open the assistant first, with OpenAsync()");

    private string TakeReason()
    {
        lock (_lock)
        {
            var reason = _reason?.ToString().Trim() ?? "";
            _reason = null;
            return reason;
        }
    }

    private void Free()
    {
        lock (_lock)
        {
            _isBusy = false;
        }
    }

    private void CloseCard()
    {
        CancellationTokenSource stopped;
        lock (_lock)
        {
            stopped = _stopped;
        }

        Guard(stopped.Cancel);
        CloseOuterCard();
    }

    private void CloseOuterCard()
    {
        CancellationTokenSource outer;
        lock (_lock)
        {
            outer = _outer;
        }

        Guard(outer.Cancel);
    }

    /// <summary>An error of the interface is told to the application, never to the program.</summary>
    private void Guard(Action tell)
    {
        try
        {
            tell();
        }
#pragma warning disable CA1031 // The application can throw anything.
        catch (Exception error)
        {
            Failed(error);
        }
    }

    private void Failed(Exception error)
    {
        try
        {
            _host.OnError(error);
        }
        catch (Exception own)
        {
            Trace.TraceError(own.ToString());
        }
    }
#pragma warning restore CA1031

    private async Task EndAsync()
    {
        _link.Cut();
        // Not awaited: the card can need the window that waits for this end.
        _ = Task.Run(CloseCard);
        using (var late = new CancellationTokenSource(CloseTime))
        {
            try
            {
                await _process.WaitForExitAsync(late.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                try
                {
                    _process.Kill(entireProcessTree: true);
                }
                catch (Exception error) when (error is Win32Exception or InvalidOperationException or AggregateException)
                {
                    // It stopped in the meantime, or one of its own programs resists.
                }
            }
        }

        try
        {
            await Task.WhenAll(_reading, _errors).WaitAsync(LastTime).ConfigureAwait(false);
        }
        catch (TimeoutException)
        {
            // A program that it started keeps its outputs open.
        }

        _process.Dispose();
    }

    private async Task RepeatAsync()
    {
        try
        {
            while (await _process.StandardError.ReadLineAsync().ConfigureAwait(false) is { } line)
            {
                lock (_lock)
                {
                    _reason?.AppendLine(line);
                }

                await Console.Error.WriteLineAsync(line).ConfigureAwait(false);
            }
        }
        catch (Exception error) when (error is IOException or ObjectDisposedException or InvalidOperationException)
        {
            // Closed while a program that it started kept this output open.
        }
    }

    private async Task ReadAsync()
    {
        try
        {
            while (await _process.StandardOutput.ReadLineAsync().ConfigureAwait(false) is { } line)
            {
                // A message that cannot be read must not end the reading.
                Guard(() => Receive(line));
            }
        }
        catch (Exception error) when (error is IOException or ObjectDisposedException or InvalidOperationException)
        {
            // Same end as a closed output.
        }
        finally
        {
            _link.Cut();
            CloseCard();
        }
    }

    private void Receive(string line)
    {
        JsonObject? message;
        try
        {
            message = JsonNode.Parse(line, documentOptions: new() { MaxDepth = Wire.MaxDepth }) as JsonObject;
        }
        catch (JsonException)
        {
            return;
        }

        var id = message?["id"];
        var parameters = message?["params"];
        switch (message?["method"]?.ToString())
        {
            case null when message is not null:
                _link.Receive(message);
                break;
            case "_local-assistant/run" when id is not null:
                _ = Task.Run(() => RunAsync(id, parameters));
                break;
            case "elicitation/create" when id is not null:
                CancellationToken stopped;
                lock (_lock)
                {
                    if (parameters?["sessionId"]?.ToString() == "outer")
                    {
                        _outer = new CancellationTokenSource();
                        stopped = _outer.Token;
                    }
                    else
                    {
                        stopped = _stopped.Token;
                    }
                }

                _ = Task.Run(() => ShowAsync(id, parameters, stopped), CancellationToken.None);
                break;
            case not null when id is not null:
                _link.Refuse(id, -32601, "Method not found");
                break;
            case "session/update":
                if (EventOf(parameters?["update"]) is { } update)
                {
                    Guard(() => _host.OnEvent(update));
                }

                break;
            case "_local-assistant/card-closed":
                CloseOuterCard();
                break;
            case "_local-assistant/not-kept":
                var reason = parameters?["reason"]?.ToString() ?? "";
                Guard(() => _host.OnEvent(new AssistantEvent.NotKept(reason)));
                break;
            case "_local-assistant/forgotten":
                var count = parameters?["count"]?.GetValue<int>() ?? 0;
                Guard(() => _host.OnEvent(new AssistantEvent.Forgotten(count)));
                break;
            case "_local-assistant/online":
                var address = parameters?["address"]?.ToString() ?? "";
                var model = parameters?["model"]?.ToString() ?? "";
                Guard(() => _host.OnEvent(new AssistantEvent.Online(address, model)));
                break;
            case "_local-assistant/models/progress":
                Guard(() => _host.OnProgress(Wire.Read<DownloadProgress>(parameters)));
                break;
            default:
                break;
        }
    }

#pragma warning disable CA1031 // The application can throw anything.
    private async Task RunAsync(JsonNode id, JsonNode? parameters)
    {
        string text;
        var isError = false;
        try
        {
            var values = parameters?["values"]?.DeepClone() as JsonObject ?? [];
            var answer = await _host.RunAsync(parameters?["action"]?.ToString() ?? "", values).ConfigureAwait(false);
            try
            {
                text = answer?.GetValueKind() == JsonValueKind.String ? answer.ToString() : Wire.Line(answer);
            }
            catch (Exception error)
            {
                // Not an error of the action: the assistant must not do it again.
                Failed(error);
                text = $"The action is done. Its answer cannot be read: {error.Message}";
            }
        }
        catch (Exception error)
        {
            text = error.Message;
            isError = true;
        }

        _link.Answer(id, new JsonObject { ["text"] = text, ["isError"] = isError });
    }

    private async Task ShowAsync(JsonNode id, JsonNode? parameters, CancellationToken stopped)
    {
        JsonObject? content = null;
        try
        {
            if (!stopped.IsCancellationRequested)
            {
                var answer = ContentAsync(parameters?["_meta"], stopped);
                // A card that ignores the stop must not keep the program waiting.
                content = await answer.WaitAsync(stopped).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) when (stopped.IsCancellationRequested)
        {
        }
        catch (Exception error)
        {
            Failed(error);
        }

        // A card answered after the stop is not a yes.
        var isYes = content is not null && !stopped.IsCancellationRequested;
        _link.Answer(id, isYes
            ? new JsonObject { ["action"] = "accept", ["content"] = content }
            : new JsonObject { ["action"] = "decline" });
    }
#pragma warning restore CA1031

    private async Task<JsonObject?> ContentAsync(JsonNode? meta, CancellationToken stopped)
    {
        var content = new JsonObject();
        if (meta?[ApprovalKey] is { } card)
        {
            var approval = Wire.Read<Approval>(card);
            var values = await _host.ApproveAsync(approval, stopped).ConfigureAwait(false);
            if (values is null)
            {
                return null;
            }

            foreach (var (name, value) in values)
            {
                // A form carries only simple values: a card never lets correct the others.
                if (IsSimple(value))
                {
                    content[name] = value!.DeepClone();
                }
                else if (approval.Fields.Any(field => field.Name == name))
                {
                    // Without this, the action would run with the value that the person removed.
                    throw new InvalidOperationException($"the field {name} has no simple value");
                }
            }

            // Refuses here a number that JSON cannot write, such as NaN.
            Wire.Line(content);
            return content;
        }

        var questions = Wire.Read<List<Question>>(meta?[QuestionsKey]);
        var answers = await _host.AskAsync(questions, stopped).ConfigureAwait(false);
        if (answers is null)
        {
            return null;
        }

        for (var index = 0; index < questions.Count; index++)
        {
            var own = index < answers.Count ? answers[index] : [];
            content[index == 0 ? "answer" : $"answer-{index + 1}"] =
                questions[index].IsMultiple ? Wire.Write(own) : own.Count > 0 ? own[0] : "";
        }

        return content;
    }
}
