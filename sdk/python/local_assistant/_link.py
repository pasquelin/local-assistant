"""JSON-RPC on the input and output of the program, one message per line."""

from __future__ import annotations

import asyncio
import itertools
import json
from collections.abc import Callable

from .types import AssistantError, Json, MissingModels, Model, OnlineNotAccepted, OnlineWarning

CLOSED = "the assistant is closed, or its program stopped"


def compact(value: Json) -> str:
    """JSON without spaces: the model reads fewer words."""
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def model_of(own: Json) -> Model:
    return Model(
        id=own["id"],
        role=own["role"],
        name=own["name"],
        publisher=own["publisher"],
        license=own["license"],
        bytes=own["bytes"],
        is_present=own["isPresent"],
        is_chosen=own["isChosen"],
        online=own.get("online"),
    )


def _error_of(error: Json) -> AssistantError:
    data = error.get("data")
    if isinstance(data, dict) and "missingModels" in data:
        return MissingModels([model_of(own) for own in data["missingModels"]])
    if isinstance(data, dict) and "onlineModel" in data:
        own = data["onlineModel"]
        return OnlineNotAccepted(OnlineWarning(own["address"], own["model"], own["text"], own["hasKey"]))
    return AssistantError(data if isinstance(data, str) else str(error.get("message")))


class Link:
    def __init__(
        self,
        reader: asyncio.StreamReader,
        writer: asyncio.StreamWriter,
        receive: Callable[[str, Json, Json], None],
        ended: Callable[[], None],
    ) -> None:
        self._reader = reader
        self._writer = writer
        self._receive = receive
        self._ended = ended
        self._waiting: dict[int, asyncio.Future[Json]] = {}
        self._count = itertools.count()
        self._is_open = True
        #: Ends when the program closes its output.
        self.reading = asyncio.create_task(self._read())

    def send(self, message: dict[str, Json]) -> None:
        if self._is_open:
            line = compact({"jsonrpc": "2.0", **message}) + "\n"
            # A name of file can carry characters that no text can: the rest of the line must go.
            self._writer.write(line.encode(errors="replace"))

    def request(self, method: str, params: Json) -> asyncio.Future[Json]:
        """Sends now, and gives the answer later: a stop sent just after cannot arrive first."""
        answer: asyncio.Future[Json] = asyncio.get_running_loop().create_future()
        if not self._is_open:
            answer.set_exception(AssistantError(CLOSED))
            return answer
        number = next(self._count)
        self._waiting[number] = answer
        self.send({"id": number, "method": method, "params": params})
        return answer

    def cut(self) -> None:
        """Closes the input of the program, and refuses the requests that wait."""
        self._is_open = False
        self._writer.close()
        for answer in self._waiting.values():
            if not answer.done():
                answer.set_exception(AssistantError(CLOSED))

    async def _read(self) -> None:
        try:
            while line := await self._reader.readline():
                try:
                    message = json.loads(line)
                except ValueError:
                    continue
                if "method" in message:
                    self._receive(message["method"], message.get("params") or {}, message.get("id"))
                    continue
                answer = self._waiting.pop(message.get("id"), None)
                if answer is None or answer.done():
                    continue
                if "error" in message:
                    answer.set_exception(_error_of(message["error"]))
                else:
                    answer.set_result(message.get("result"))
        except ConnectionError:
            pass  # The program stopped: same end as a closed output.
        finally:
            self.cut()
            self._ended()
