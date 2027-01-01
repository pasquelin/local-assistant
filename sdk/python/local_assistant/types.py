"""What the application gives to the assistant, and receives from it."""

from __future__ import annotations

from collections.abc import Awaitable, Callable, Mapping, Sequence
from dataclasses import dataclass, field
from typing import Any, Literal, TypeAlias, TypedDict, Union

#: A value as JSON: text, number, boolean, None, list or dictionary.
Json: TypeAlias = Any
Values: TypeAlias = dict[str, Json]


class Translated(TypedDict):
    """The same text in each language."""

    en: str
    fr: str


class _Danger(TypedDict):
    effect: str


class Danger(_Danger, total=False):
    """Always asks for approval, whatever the settings."""

    isFinal: bool


class _Action(TypedDict):
    id: str
    title: str
    operation: Literal["read", "write"]


class Action(_Action, total=False):
    """What the assistant can do. `write` asks for the approval of the person."""

    about: str
    #: JSON Schema of the values.
    input: dict[str, Json]
    danger: Danger


class VocabularyEntry(TypedDict, total=False):
    """Words and sentences of the persons, for one action. They improve the search a lot."""

    purpose: str
    words: list[str]
    phrases: list[str]


class Record(TypedDict):
    """A type that the person names: the assistant finds it with this read action."""

    label: Translated
    action: str
    key: str


class Document(TypedDict):
    title: str
    text: str


class _Application(TypedDict):
    name: str


class Application(_Application, total=False):
    """The application, as the assistant knows it. Same names as in its JSON file."""

    purpose: Translated
    actions: list[Action]
    #: By language, then by identifier of the action.
    vocabulary: dict[str, dict[str, VocabularyEntry]]
    records: list[Record]
    documents: list[Document]


@dataclass(frozen=True)
class Line:
    label: str
    value: str


@dataclass(frozen=True)
class Field:
    name: str
    label: str
    value: Json
    schema: dict[str, Json]


@dataclass(frozen=True)
class Approval:
    """What the person reads before a change."""

    id: str
    action: str
    effect: str
    is_final: bool
    #: Already made once for the same request: only a person can want it again.
    is_repeated: bool
    #: Values to read.
    lines: list[Line]
    #: Values that the person can correct.
    fields: list[Field]


@dataclass(frozen=True)
class Question:
    """Without choices, the person writes. With `is_multiple`, they can take several choices."""

    question: str
    choices: list[str]
    is_multiple: bool


@dataclass(frozen=True)
class Model:
    id: str
    role: Literal["conversation", "meaning", "ranking"]
    name: str
    publisher: str
    license: str
    bytes: int
    is_present: bool
    is_chosen: bool
    online: str | None = None
    """Service that receives the conversation. None: the model is on the computer."""


@dataclass(frozen=True)
class OnlineWarning:
    """What the person must know before they agree to use an online model."""

    address: str
    model: str
    text: str
    has_key: bool
    """A key is already in the protected storage of the system."""


@dataclass(frozen=True)
class Progress:
    """The bytes already present of a download."""

    id: str
    present: int
    bytes: int


@dataclass(frozen=True)
class Text:
    text: str


@dataclass(frozen=True)
class Started:
    id: str
    title: str
    is_change: bool
    action: str | None
    values: Json


@dataclass(frozen=True)
class Ended:
    id: str
    is_done: bool


@dataclass(frozen=True)
class Forgotten:
    """The memory was full: this number of old messages is forgotten. Tell the person."""

    count: int


@dataclass(frozen=True)
class NotKept:
    """The last answer is not in the file of the conversation. Tell the person."""

    reason: str


@dataclass(frozen=True)
class Person:
    """A former request, while a kept conversation opens again."""

    text: str


@dataclass(frozen=True)
class Conversation:
    """A conversation that the person keeps on this computer."""

    id: str
    title: str
    changed: str
    """Date and time, ISO 8601."""


@dataclass(frozen=True)
class Online:
    """The conversation leaves the computer for this request. Always show it."""

    address: str
    model: str


Event: TypeAlias = Union[Text, Started, Ended, Forgotten, Online, Person, NotKept]
Outcome: TypeAlias = Literal["done", "stopped", "too_long"]


@dataclass(frozen=True)
class CommandServer:
    """An MCP server that the assistant starts."""

    name: str
    command: str
    args: Sequence[str] = ()
    env: Mapping[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class HttpServer:
    """An MCP server on the network."""

    name: str
    url: str
    headers: Mapping[str, str] = field(default_factory=dict)


McpServer: TypeAlias = Union[CommandServer, HttpServer]

#: Executes an action with the rights of the person. An exception is told to the assistant.
Run: TypeAlias = Callable[[str, Values], Union[Json, Awaitable[Json]]]
#: Shows the card. None refuses; the corrected values accept. An exception refuses.
Approve: TypeAlias = Callable[[Approval], Awaitable[Union[Values, None]]]
#: Asks the person, in one form. Gives the answers to each question, in the same order. None if they close it.
Ask: TypeAlias = Callable[[list[Question]], Awaitable[Union[list[list[str]], None]]]


class AssistantError(Exception):
    """The reason given by the program, or the link that is closed."""


class MissingModels(AssistantError):
    """The models chosen in the settings are not on this computer: ask the person, then download."""

    def __init__(self, models: list[Model]) -> None:
        super().__init__("missing models: " + ", ".join(model.id for model in models))
        self.models = models


class OnlineNotAccepted(AssistantError):
    """The person did not agree to use the online model: show `warning.text`, then call `accept_online`."""

    def __init__(self, warning: OnlineWarning) -> None:
        super().__init__(f"the online model is not accepted: {warning.address}")
        self.warning = warning
