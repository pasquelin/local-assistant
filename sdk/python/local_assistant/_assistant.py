from __future__ import annotations

import asyncio
import inspect
import logging
import math
import os
import sys
from collections.abc import Callable, Coroutine, Sequence
from types import TracebackType

from ._link import Link, compact, model_of
from .types import (
    Application,
    Approval,
    Approve,
    Ask,
    AssistantError,
    CommandServer,
    Ended,
    Event,
    Field,
    Conversation,
    Forgotten,
    NotKept,
    Online,
    Person,
    Json,
    Line,
    McpServer,
    Model,
    Outcome,
    Progress,
    Question,
    Run,
    Started,
    Text,
    Values,
)

OUTER = "outer"
APPROVAL = "local-assistant/approval"
QUESTIONS = "local-assistant/questions"
#: Time given to the program to free its memory before it is killed.
CLOSE_TIME = 3
#: Time given to read its last words: a program that it started can keep them open.
LAST_TIME = 1
#: Longest message. The default of asyncio, 64 KB, is too short for a page of data.
LONGEST = 2**30


class LocalAssistant:
    """The assistant of one application, in its own program.

    When the person stops the request, the card or the question is cancelled
    (`asyncio.CancelledError`): close its window there.
    """

    def __init__(self) -> None:
        raise TypeError("use: await LocalAssistant.start(…)")

    _process: asyncio.subprocess.Process
    _link: Link

    @classmethod
    async def start(
        cls,
        *,
        program: str | os.PathLike[str],
        application: Application,
        run: Run,
        approve: Approve,
        ask: Ask,
        on_event: Callable[[Event], None] | None = None,
        on_error: Callable[[Exception], None] | None = None,
        on_progress: Callable[[Progress], None] | None = None,
        settings: dict[str, Json] | None = None,
        mcp_servers: Sequence[McpServer] = (),
    ) -> LocalAssistant:
        """Starts the program. The models open later, with `open`.

        `on_error` receives the exception of a card or a question: the answer is then no.
        """
        own = cls.__new__(cls)
        own._application = application
        own._servers = mcp_servers
        own._run, own._approve, own._ask = run, approve, ask
        own._on_event = on_event or (lambda _: None)
        own._on_error = on_error or (lambda _: None)
        own._on_progress = on_progress or (lambda _: None)
        own._session = None
        own._is_busy = False
        own._is_stopped = False
        own._cards = set()
        own._outer_cards = set()
        own._tasks = set()
        own._closing = None
        options = ["--settings", compact(settings)] if settings else []
        own._process = await asyncio.create_subprocess_exec(
            program,
            *options,
            "acp",
            stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
            limit=LONGEST,
        )
        reader, writer, errors = own._process.stdout, own._process.stdin, own._process.stderr
        assert reader and writer and errors
        own._reason = []
        own._errors = asyncio.create_task(own._repeat(errors))
        own._link = Link(reader, writer, own._receive, own._end_cards)
        try:
            capabilities: Json = {"elicitation": {"form": {}}}
            hello = {"protocolVersion": 1, "clientCapabilities": capabilities}
            await own._link.request("initialize", hello)
        except AssistantError as error:
            await own.close()
            raise AssistantError("".join(own._reason).strip() or str(error)) from error
        except BaseException:
            await own.close()
            raise
        own._reason = None
        return own

    #: Written by the program before its start: tells why it refuses to start.
    _reason: list[str] | None
    _errors: asyncio.Task[None]
    _application: Application
    _servers: Sequence[McpServer]
    _run: Run
    _approve: Approve
    _ask: Ask
    _on_event: Callable[[Event], None]
    _on_error: Callable[[Exception], None]
    _on_progress: Callable[[Progress], None]
    _session: str | None
    _is_busy: bool
    _is_stopped: bool
    #: Closed when the request stops.
    _cards: set[asyncio.Task[None]]
    _outer_cards: set[asyncio.Task[None]]
    """Cards that another assistant asks for: a stop of the request does not close them."""
    _tasks: set[asyncio.Task[None]]
    _closing: asyncio.Task[None] | None

    async def __aenter__(self) -> LocalAssistant:
        return self

    async def __aexit__(
        self,
        kind: type[BaseException] | None,
        error: BaseException | None,
        trace: TracebackType | None,
    ) -> None:
        await self.close()

    async def open(self) -> list[str]:
        """Opens the models, and starts an empty conversation. Raises `MissingModels` if one is absent,
        and `OnlineNotAccepted` if the person must agree first.

        Gives the MCP servers that do not answer: the others work.
        """
        # In its own task: `open` can be called from a card, and it closes this card.
        return await asyncio.shield(asyncio.create_task(self._open()))

    async def resume(self, conversation: str) -> list[str]:
        """Continues a kept conversation, as `open`.

        All that was said arrives first in `on_event`, with the events `Person` and `Text`.
        """
        return await asyncio.shield(asyncio.create_task(self._open(conversation)))

    async def conversations(self) -> list[Conversation]:
        """The kept conversations of this application, the most recent first."""
        params = {"_meta": {"local-assistant/name": self._application["name"]}}
        answer = await self._link.request("session/list", params)
        return [
            Conversation(own["sessionId"], own.get("title") or "", own.get("updatedAt") or "")
            for own in answer["sessions"]
        ]

    async def delete_conversation(self, id: str) -> None:
        """Deletes the file. The conversation closes if it is open."""
        # In its own task, as `open`.
        await asyncio.shield(asyncio.create_task(self._delete(id)))

    async def _delete(self, id: str) -> None:
        if self._session == id:
            self.stop()
            self._session = None
        await self._link.request("session/delete", {"sessionId": id})

    async def _open(self, conversation: str | None = None) -> list[str]:
        params: dict[str, Json] = {
            "cwd": os.getcwd(),
            "mcpServers": [_server_of(server) for server in self._servers],
            "_meta": {"local-assistant/application": self._application},
        }
        # Its card must not stay. Told to the program too: if it refuses this opening, the request would continue.
        self.stop()
        if conversation is None:
            answer = await self._link.request("session/new", params)
            self._session = answer["sessionId"]
        else:
            answer = await self._link.request("session/load", {"sessionId": conversation, **params})
            self._session = conversation
        return list((answer.get("_meta") or {}).get("local-assistant/problems") or [])

    async def ask(self, request: str) -> Outcome:
        """Answers a request. The text arrives piece by piece in `on_event`.

        To cancel it also stops the request.
        """
        session = self._opened()
        if self._is_busy:
            raise AssistantError("a request is already in progress")
        self._is_busy = True
        self._is_stopped = False
        prompt = [{"type": "text", "text": request}]
        asking = self._link.request("session/prompt", {"sessionId": session, "prompt": prompt})
        # Free only when the program has really finished, even if the caller no longer waits.
        asking.add_done_callback(self._free)
        try:
            answer = await asyncio.shield(asking)
        except asyncio.CancelledError:
            self.stop()
            raise
        reason = answer["stopReason"]
        if reason == "cancelled":
            return "stopped"
        return "done" if reason == "end_turn" else "too_long"

    def _free(self, asking: asyncio.Future[Json]) -> None:
        self._is_busy = False
        if not asking.cancelled():
            asking.exception()  # Already given to the caller, if they still wait.

    def stop(self) -> None:
        """Stops the request in progress, and closes its card."""
        if self._session:
            self._link.send({"method": "session/cancel", "params": {"sessionId": self._session}})
        self._close_cards()

    def _close_cards(self) -> None:
        self._is_stopped = True
        for card in self._cards:
            card.cancel()

    def _close_outer_cards(self) -> None:
        for card in self._outer_cards:
            card.cancel()

    def _end_cards(self) -> None:
        self._close_cards()
        self._close_outer_cards()

    async def use_model(self, id: str) -> None:
        """Changes the conversation model, and keeps the conversation."""
        params = {"sessionId": self._opened(), "configId": "model", "value": id}
        await self._link.request("session/set_config_option", params)

    async def models(self) -> list[Model]:
        return await self._models("list", {})

    async def download_model(self, id: str) -> list[Model]:
        """Downloads a model, or the rest of it. `on_progress` receives the bytes."""
        return await self._models("download", {"id": id})

    def stop_download(self, id: str) -> None:
        self._link.send({"method": "_local-assistant/models/stop", "params": {"id": id}})

    async def remove_model(self, id: str) -> list[Model]:
        return await self._models("remove", {"id": id})

    async def accept_online(self, address: str, key: str | None = None) -> None:
        """The person agreed to send the conversation to this address, the one of `OnlineNotAccepted`.

        The key goes to the protected storage of the system. Without a key, the present one stays.
        """
        await self._online("accept", {"address": address, "key": key})

    async def refuse_online(self) -> None:
        """Nothing leaves the computer any more. Open again if the conversation used the online model."""
        await self._online("refuse", {})

    async def close(self) -> None:
        """Stops the program: the memory is free, and a conversation that is not kept is erased."""
        # In its own task: `close` can be called from a card, and it closes this card.
        if self._closing is None:
            self._closing = asyncio.create_task(self._end())
        await asyncio.shield(self._closing)

    async def _end(self) -> None:
        self._end_cards()
        self._link.cut()
        try:
            await asyncio.wait_for(self._process.wait(), CLOSE_TIME)
        except asyncio.TimeoutError:
            self._process.kill()
            await self._process.wait()
        reading = {self._link.reading, self._errors}
        _, late = await asyncio.wait(reading, timeout=LAST_TIME)
        for task in late:
            task.cancel()
        await asyncio.gather(*reading, return_exceptions=True)

    async def _repeat(self, errors: asyncio.StreamReader) -> None:
        """Repeats the errors of the program on the error output of the application."""
        while line := await errors.readline():
            text = line.decode(errors="replace")
            if self._reason is not None:
                self._reason.append(text)
            try:
                if sys.stderr:  # None in a Windows application without a console.
                    sys.stderr.write(text)
            except (OSError, ValueError):
                pass  # Nobody can read it, but the program must be able to write.

    async def _online(self, command: str, params: dict[str, Json]) -> None:
        params = {"application": self._application["name"], **params}
        await self._link.request(f"_local-assistant/online/{command}", params)

    async def _models(self, command: str, params: dict[str, Json]) -> list[Model]:
        answer = await self._link.request(f"_local-assistant/models/{command}", params)
        return [model_of(own) for own in answer["models"]]

    def _opened(self) -> str:
        if not self._session:
            raise AssistantError("call open() first")
        return self._session

    def _receive(self, method: str, params: Json, id: Json) -> None:
        if method == "_local-assistant/run" and id is not None:
            self._start(self._tasks, self._answer_run(id, params["action"], params["values"]))
        elif method == "elicitation/create" and id is not None:
            meta = params.get("_meta") or {}
            if params.get("sessionId") == OUTER:
                self._show(self._outer_cards, id, meta)
            # The card of a stopped request can arrive after the stop.
            elif self._is_stopped:
                self._link.send({"id": id, "result": {"action": "decline"}})
            else:
                self._show(self._cards, id, meta)
        elif id is not None:
            error = {"code": -32601, "message": "Method not found"}
            self._link.send({"id": id, "error": error})
        elif method == "session/update":
            if event := _event_of(params["update"]):
                self._told(self._on_event, event)
        elif method == "_local-assistant/forgotten":
            self._told(self._on_event, Forgotten(params["count"]))
        elif method == "_local-assistant/card-closed":
            self._close_outer_cards()
        elif method == "_local-assistant/not-kept":
            self._told(self._on_event, NotKept(params["reason"]))
        elif method == "_local-assistant/online":
            self._told(self._on_event, Online(params["address"], params["model"]))
        elif method == "_local-assistant/models/progress":
            progress = Progress(params["id"], params["present"], params["bytes"])
            self._told(self._on_progress, progress)

    def _told(self, tell: Callable[[Json], None], value: Event | Progress) -> None:
        try:
            tell(value)
        except Exception as error:  # An error of the interface must not cut the link.
            self._failed(error)

    def _failed(self, error: Exception) -> None:
        try:
            self._on_error(error)
        except Exception:
            logging.getLogger("local_assistant").exception("on_error failed")

    @staticmethod
    def _start(tasks: set[asyncio.Task[None]], work: Coroutine[None, None, None]) -> asyncio.Task[None]:
        task = asyncio.create_task(work)
        tasks.add(task)
        task.add_done_callback(tasks.discard)
        return task

    async def _answer_run(self, id: Json, action: str, values: Values) -> None:
        is_error = False
        try:
            answer = self._run(action, values)
            if inspect.isawaitable(answer):
                answer = await answer
        # The SDK never cancels an action: a cancellation comes from the application.
        except (Exception, asyncio.CancelledError) as error:
            text, is_error = str(error) or type(error).__name__, True
        else:
            try:
                text = answer if isinstance(answer, str) else compact(answer)
            except (TypeError, ValueError, RecursionError) as error:
                # Not an error of the action: the assistant must not do it again.
                text = f"The action is done. Its answer cannot be read: {error}"
                self._failed(error)
        self._link.send({"id": id, "result": {"text": text, "isError": is_error}})

    def _show(self, cards: set[asyncio.Task[None]], id: Json, meta: Json) -> None:
        content: Json = None

        async def work() -> None:
            nonlocal content
            try:
                content = await self._content(meta)
            except Exception as error:
                self._failed(error)

        def answer(card: asyncio.Task[None]) -> None:
            # A card closed before its first step answers too. Answered after the stop, it is not a yes.
            is_stopped = card.cancelled() or (cards is self._cards and self._is_stopped)
            is_yes = content is not None and not is_stopped
            result = {"action": "accept", "content": content} if is_yes else {"action": "decline"}
            self._link.send({"id": id, "result": result})

        self._start(cards, work()).add_done_callback(answer)

    async def _content(self, meta: Json) -> Values | None:
        if APPROVAL in meta:
            approval = _approval_of(meta[APPROVAL])
            values = await self._approve(approval)
            if values is None:
                return None
            for field in approval.fields:
                # Without this, the action would run with the value that the person removed.
                if field.name in values and not _is_simple(values[field.name]):
                    raise ValueError(f"the field {field.name} has no simple value")
            # A form carries only simple values: a card never lets correct the others.
            return {name: own for name, own in values.items() if _is_simple(own)}
        questions = [
            Question(own["question"], own["choices"], own["isMultiple"]) for own in meta[QUESTIONS]
        ]
        answers = await self._ask(questions)
        if answers is None:
            return None
        named: Values = {}
        for index, question in enumerate(questions):
            own = answers[index] if index < len(answers) else []
            name = f"answer-{index + 1}" if index else "answer"
            own = [str(one) for one in own]
            named[name] = own if question.is_multiple else (own[0] if own else "")
        return named


def _is_simple(value: Json) -> bool:
    return isinstance(value, (str, int)) or (isinstance(value, float) and math.isfinite(value))


def _server_of(server: McpServer) -> Json:
    def pairs(values: Json) -> Json:
        return [{"name": name, "value": value} for name, value in values.items()]

    if isinstance(server, CommandServer):
        return {
            "name": server.name,
            "command": server.command,
            "args": list(server.args),
            "env": pairs(server.env),
        }
    return {"type": "http", "name": server.name, "url": server.url, "headers": pairs(server.headers)}


def _approval_of(own: Json) -> Approval:
    return Approval(
        id=own["id"],
        action=own["action"],
        effect=own["effect"],
        is_final=own["isFinal"],
        is_repeated=own["isRepeated"],
        lines=[Line(line["label"], line["value"]) for line in own["lines"]],
        fields=[Field(one["name"], one["label"], one["value"], one["schema"]) for one in own["fields"]],
    )


def _event_of(update: Json) -> Event | None:
    kind = update.get("sessionUpdate")
    if kind in ("agent_message_chunk", "user_message_chunk"):
        text = update["content"].get("text")
        if not isinstance(text, str):
            return None
        return Text(text) if kind == "agent_message_chunk" else Person(text)
    if kind == "tool_call":
        own = update.get("rawInput") or {}
        is_change = update.get("kind") == "edit"
        return Started(update["toolCallId"], update["title"], is_change, own.get("action"), own.get("values"))
    if kind == "tool_call_update":
        return Ended(update["toolCallId"], update.get("status") == "completed")
    return None
