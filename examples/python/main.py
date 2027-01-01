"""The assistant of the fictional library, with the Python SDK, in a terminal."""

from __future__ import annotations

import asyncio
import json
import os
from collections.abc import Callable
from pathlib import Path
from typing import Any

from local_assistant import (
    Application,
    Approval,
    AssistantError,
    Ended,
    Event,
    Forgotten,
    Json,
    LocalAssistant,
    Online,
    MissingModels,
    Model,
    Progress,
    Question,
    Started,
    Text,
    Values,
)

ROOT = Path(__file__).resolve().parents[2]
LIBRARY = ROOT / "examples/library"


class Library:
    """Four actions are enough for an example. The Rust example executes all of them."""

    def __init__(self) -> None:
        self.data: dict[str, Any] = json.loads((LIBRARY / "data.json").read_text(encoding="utf-8"))
        self.actions: dict[str, Callable[..., Json]] = {
            "list_books": self.list_books,
            "list_members": self.list_members,
            "list_loans": self.list_loans,
            "extend_loan": self.extend_loan,
        }

    def application(self) -> Application:
        whole: Application = json.loads((LIBRARY / "application.json").read_text(encoding="utf-8"))
        whole["actions"] = [own for own in whole["actions"] if own["id"] in self.actions]
        return whole

    def run(self, action: str, values: Values) -> Json:
        return self.actions[action](**values)

    def find(self, kind: str, id: str) -> Json:
        for record in self.data[kind]:
            if record["id"] == id:
                return record
        raise ValueError(f"{id} does not exist")

    def list_books(self, query: str = "") -> Json:
        books = self.data["books"]
        return [book for book in books if query.lower() in f"{book['title']} {book['author']}".lower()]

    def list_members(self, query: str = "") -> Json:
        return [member for member in self.data["members"] if query.lower() in member["name"].lower()]

    def list_loans(self, memberId: str = "", bookId: str = "", late: bool = False) -> Json:
        return [
            {
                **loan,
                "book": self.find("books", loan["bookId"])["title"],
                "member": self.find("members", loan["memberId"])["name"],
            }
            for loan in self.data["loans"]
            if memberId in ("", loan["memberId"])
            and bookId in ("", loan["bookId"])
            and (not late or loan["daysLeft"] < 0)
        ]

    def extend_loan(self, loanId: str, days: int) -> Json:
        loan = self.find("loans", loanId)
        loan["daysLeft"] += days
        return loan


async def answer(question: str) -> str:
    return await asyncio.to_thread(input, question + " ")


async def agrees(question: str) -> bool:
    return (await answer(question + " (yes/no)")).strip().lower() == "yes"


async def approve(approval: Approval) -> Values | None:
    print(f"\n{approval.action} {approval.effect}")
    for line in approval.lines:
        print(f"  {line.label}: {line.value}")
    for field in approval.fields:
        print(f"  {field.label}: {field.value}")
    if not await agrees("Accept?"):
        return None
    return {field.name: field.value for field in approval.fields}


async def ask(questions: list[Question]) -> list[list[str]]:
    answers = []
    for own in questions:
        print("\n" + "\n  - ".join([own.question, *own.choices]))
        given = await answer("Your answers, with a comma between them:" if own.is_multiple else "Your answer:")
        answers.append([one.strip() for one in given.split(",")] if own.is_multiple else [given])
    return answers


def on_event(event: Event) -> None:
    match event:
        case Text(text):
            print(text, end="", flush=True)
        case Started(title=title):
            print(f"… {title}")
        case Ended(is_done=False):
            print("  not done")
        case Forgotten(count):
            print(f"({count} old messages are forgotten)")
        case Online(address, model):
            print(f"(online model: {model}, {address})")


def on_progress(progress: Progress) -> None:
    print(f"\r{progress.id}: {progress.present * 100 // max(progress.bytes, 1)} %", end="", flush=True)


async def download(assistant: LocalAssistant, models: list[Model]) -> bool:
    """Nothing is downloaded without a yes."""
    for model in models:
        size = f"{model.bytes // 1_000_000} MB, licence {model.license}"
        if not await agrees(f"Download {model.name} ({size})?"):
            return False
        await assistant.download_model(model.id)
        print()
    return True


async def main() -> None:
    library = Library()
    async with await LocalAssistant.start(
        program=os.environ.get("LOCAL_ASSISTANT", ROOT / "target/release/local-assistant"),
        application=library.application(),
        settings=json.loads(os.environ.get("SETTINGS", "{}")),
        run=library.run,
        approve=approve,
        ask=ask,
        on_event=on_event,
        on_error=lambda error: print(f"\n{error!r}"),
        on_progress=on_progress,
    ) as assistant:
        print("The models open…")
        try:
            await assistant.open()
        except MissingModels as error:
            if not await download(assistant, error.models):
                return
            await assistant.open()
        while True:
            try:
                request = await answer("\n>")
            except EOFError:
                return
            if request.strip():
                try:
                    await assistant.ask(request)
                except AssistantError as error:
                    print(error, end="")
                print()


asyncio.run(main())
