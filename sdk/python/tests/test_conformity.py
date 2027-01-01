"""Plays each case of `sdk/conformity`: `cargo build -p local-assistant-replay` first."""

from __future__ import annotations

import asyncio
import json
import sys
import tempfile
import unittest
from dataclasses import asdict
from datetime import date
from pathlib import Path
from typing import Any

from local_assistant import (
    Approval,
    AssistantError,
    CommandServer,
    Event,
    HttpServer,
    Json,
    LocalAssistant,
    McpServer,
    MissingModels,
    OnlineNotAccepted,
    Progress,
    Question,
    Values,
)

ROOT = Path(__file__).resolve().parents[3]
PROGRAM = ROOT / "target/debug" / ("local-assistant-replay" + (".exe" if sys.platform == "win32" else ""))
CASES = sorted((ROOT / "sdk/conformity").glob("*.json"))

#: Start and opening of a recorded exchange.
OPENED: list[Json] = [
    {"get": [{"id": "$a", "method": "initialize"}]},
    {"send": {"id": "$a", "result": {}}},
    {"get": [{"id": "$b", "method": "session/new"}]},
    {"send": {"id": "$b", "result": {"sessionId": "s"}}},
]


def camel(own: Any) -> Any:
    """The names of the JSON files: `is_final` becomes `isFinal`. The values stay exact."""
    if isinstance(own, list):
        return [camel(one) for one in own]
    if not hasattr(own, "__dataclass_fields__"):
        return own
    named = {}
    for name in own.__dataclass_fields__:
        first, *others = name.split("_")
        value = getattr(own, name)
        # Absent from the messages of the program.
        if name != "online" or value is not None:
            named[first + "".join(word.title() for word in others)] = camel(value)
    return named


def event_as_json(event: Event) -> Json:
    own = camel(event)
    if own.get("action", "") is None:
        del own["action"]
    return {"type": type(event).__name__[0].lower() + type(event).__name__[1:], **own}


def server_of(own: Json) -> McpServer:
    return CommandServer(**own) if "command" in own else HttpServer(**own)


class Player:
    def __init__(self, case: Json) -> None:
        self.case = case
        self.problems: list[str] = []
        self.events: list[Json] = []
        self.progress: list[Json] = []
        self.errors: list[Exception] = []
        self.assistant: LocalAssistant | None = None

    def same(self, given: Any, expected: Any) -> None:
        # An assertion inside a card is only a no for the assistant: keep it for the end.
        if given != expected:
            self.problems.append(f"\n  given:    {given}\n  expected: {expected}")

    def assertion(self, is_right: bool, problem: str) -> None:
        if not is_right:
            self.problems.append(problem)

    def next(self, kind: str) -> Json:
        return self.case[kind].pop(0)

    async def call(self, step: Json) -> None:
        assert self.assistant
        names = {
            "useModel": "use_model",
            "downloadModel": "download_model",
            "stopDownload": "stop_download",
            "removeModel": "remove_model",
            "deleteConversation": "delete_conversation",
            "acceptOnline": "accept_online",
            "refuseOnline": "refuse_online",
        }
        function = getattr(self.assistant, names.get(step["call"], step["call"]))
        try:
            given = function(*[step[name] for name in ("with", "key") if name in step])
            if asyncio.iscoroutine(given):
                given = await given
            self.same(None, step.get("fails", step.get("missing", step.get("online"))))
            given = "tooLong" if given == "too_long" else camel(given)
            self.same(given, step.get("gives"))
        except MissingModels as error:
            self.same([model.id for model in error.models], step.get("missing"))
        except OnlineNotAccepted as error:
            self.same(camel(error.warning), step.get("online"))
        except AssistantError as error:
            self.assertion(step.get("fails", "?") in str(error), repr(error))

    def run(self, action: str, values: Values) -> Json:
        step = self.next("run")
        self.same([action, values], [step["action"], step["values"]])
        if "fails" in step:
            raise ValueError(step["fails"])
        return step["gives"]

    async def reply(self, step: Json) -> Any:
        for own in step.get("during", []):
            await self.call(own)
        await asyncio.sleep(5 if "waits" in step else 0)
        self.assertion("waits" not in step, "the card stays open")
        if "fails" in step:
            raise ValueError(step["fails"])
        return step["gives"]

    async def approve(self, approval: Approval) -> Values | None:
        step = self.next("approve")
        self.same(camel(approval), step["card"])
        answer: Values | None = await self.reply(step)
        return answer

    async def ask(self, questions: list[Question]) -> list[list[str]] | None:
        step = self.next("ask")
        self.same(camel(questions), step["questions"])
        answer: list[list[str]] | None = await self.reply(step)
        return answer

    def on_progress(self, progress: Progress) -> None:
        self.progress.append(asdict(progress))

    async def play(self, path: Path, report: Path) -> None:
        cards = self.case.get("approve", []) + self.case.get("ask", [])
        fails = sum("fails" in step or "isWrong" in step for step in cards)
        events, progress = self.case.get("events"), self.case.get("progress", [])
        try:
            self.assistant = await LocalAssistant.start(
                program=PROGRAM,
                application=self.case["application"],
                run=self.run,
                approve=self.approve,
                ask=self.ask,
                on_event=lambda event: self.events.append(event_as_json(event)),
                on_error=self.errors.append,
                on_progress=self.on_progress,
                settings={"replay": str(path), "report": str(report)},
                mcp_servers=[server_of(own) for own in self.case.get("servers", [])],
            )
        except AssistantError as error:
            self.assertion(self.case.get("start", {}).get("fails", "?") in str(error), repr(error))
        else:
            self.same("start" in self.case, False)
            async with self.assistant:
                for step in self.case["calls"]:
                    await self.call(step)
        self.same([own for kind in ("run", "approve", "ask") for own in self.case.get(kind, [])], [])
        if events is not None:
            self.same(self.events, events)
        self.same(self.progress, progress)
        self.same(len(self.errors), fails)
        self.same(report.read_text(encoding="utf-8"), "ok")


class Conformity(unittest.IsolatedAsyncioTestCase):
    async def test_every_recorded_exchange(self) -> None:
        self.assertGreaterEqual(len(CASES), 16)
        with tempfile.TemporaryDirectory() as folder:
            for path in CASES:
                with self.subTest(path.stem):
                    player = Player(json.loads(path.read_text(encoding="utf-8")))
                    await asyncio.wait_for(player.play(path, Path(folder) / path.stem), 20)
                    self.assertEqual(player.problems, [])

    async def test_a_program_that_does_not_exist(self) -> None:
        with self.assertRaises(FileNotFoundError):
            await LocalAssistant.start(
                program="/absent/local-assistant",
                application={"name": "Little Library"},
                run=lambda action, values: None,
                approve=Player({}).approve,
                ask=Player({}).ask,
            )

    async def test_a_message_longer_than_the_limit_of_asyncio(self) -> None:
        text = "a" * 200_000
        own = [
            {"get": [{"id": "$a", "method": "initialize"}]},
            {"send": {"id": "$a", "result": {}}},
            {"get": [{"id": "$b", "method": "session/new"}]},
            {"send": {"id": "$b", "result": {"sessionId": text}}},
            {"get": [{"id": "$c", "params": {"sessionId": text}}]},
            {"send": {"id": "$c", "result": {"stopReason": "end_turn"}}},
        ]
        case = {
            "application": {"name": "Little Library"},
            "calls": [{"call": "open", "gives": []}, {"call": "ask", "with": "Hello", "gives": "done"}],
        }
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "long.json"
            path.write_text(json.dumps({"exchange": own}), encoding="utf-8")
            player = Player(case)
            await asyncio.wait_for(player.play(path, Path(folder) / "report"), 20)
            self.assertEqual(player.problems, [])

    async def started(self, folder: str, steps: list[Json], **options: Any) -> LocalAssistant:
        path = Path(folder) / "case.json"
        path.write_text(json.dumps({"exchange": [*OPENED, *steps]}), encoding="utf-8")
        given: dict[str, Any] = {
            "run": lambda action, values: None,
            "approve": Player({}).approve,
            "ask": Player({}).ask,
            **options,
        }
        assistant = await LocalAssistant.start(
            program=PROGRAM,
            application={"name": "Little Library"},
            settings={"replay": str(path), "report": str(Path(folder) / "report")},
            **given,
        )
        await assistant.open()
        return assistant

    async def test_an_answer_that_cannot_be_written(self) -> None:
        answers: list[Json] = ["\udce9", date(2026, 1, 1)]
        errors: list[Exception] = []

        def on_error(error: Exception) -> None:
            errors.append(error)
            raise RuntimeError("the window is closed")

        steps: list[Json] = [{"get": [{"id": "$c", "method": "session/prompt"}]}]
        for name in ("r1", "r2"):
            call = {"action": "a", "values": {}}
            steps.append({"send": {"id": name, "method": "_local-assistant/run", "params": call}})
            steps.append({"get": [{"id": name, "result": {"isError": False}}]})
        steps.append({"send": {"id": "$c", "result": {"stopReason": "end_turn"}}})
        with tempfile.TemporaryDirectory() as folder, self.assertLogs("local_assistant"):
            run = lambda action, values: answers.pop(0)  # noqa: E731
            assistant = await self.started(folder, steps, run=run, on_error=on_error)
            self.assertEqual(await asyncio.wait_for(assistant.ask("Hello"), 5), "done")
            await assistant.close()
        self.assertEqual(len(errors), 1)

    async def test_a_stop_just_after_the_request_and_a_cancelled_action(self) -> None:
        def run(action: str, values: Values) -> Json:
            raise asyncio.CancelledError

        steps = [
            {"get": [{"id": "$c", "method": "session/prompt"}]},
            {"get": [{"method": "session/cancel"}]},
            {"send": {"id": "r", "method": "_local-assistant/run", "params": {"action": "a", "values": {}}}},
            {"get": [{"id": "r", "result": {"isError": True}}]},
            {"send": {"id": "$c", "result": {"stopReason": "cancelled"}}},
        ]
        with tempfile.TemporaryDirectory() as folder:
            assistant = await self.started(folder, steps, run=run)
            asking = asyncio.create_task(assistant.ask("Hello"))
            await asyncio.sleep(0)
            assistant.stop()
            self.assertEqual(await asyncio.wait_for(asking, 5), "stopped")
            await assistant.close()

    async def test_a_cancelled_close_still_ends_the_program(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            assistant = await self.started(folder, ["hang"])
            with self.assertRaises(asyncio.TimeoutError):
                await asyncio.wait_for(assistant.close(), 0.1)
            await asyncio.wait_for(assistant._process.wait(), 5)
            await assistant.close()

    async def test_a_cancelled_request_stays_busy_until_its_end(self) -> None:
        steps = [
            {"get": [{"id": "$c", "method": "session/prompt"}]},
            {"get": [{"method": "session/cancel"}]},
            {"get": [{"id": "$m", "method": "_local-assistant/models/list"}]},
            {"send": {"id": "$m", "result": {"models": []}}},
            {"send": {"id": "$c", "result": {"stopReason": "cancelled"}}},
            {"get": [{"id": "$n", "method": "_local-assistant/models/list"}]},
            {"send": {"id": "$n", "result": {"models": []}}},
            {"get": [{"id": "$d", "method": "session/prompt"}]},
            {"send": {"id": "$d", "result": {"stopReason": "end_turn"}}},
        ]
        with tempfile.TemporaryDirectory() as folder:
            assistant = await self.started(folder, steps)
            with self.assertRaises(asyncio.TimeoutError):
                await asyncio.wait_for(assistant.ask("Hello"), 0.1)
            with self.assertRaisesRegex(AssistantError, "already in progress"):
                await assistant.ask("Again")
            await assistant.models()
            await assistant.models()
            self.assertEqual(await assistant.ask("Again"), "done")
            await assistant.close()


if __name__ == "__main__":
    unittest.main()
