from __future__ import annotations

import asyncio
from types import TracebackType
from typing import Any, Self

import httpx

from lean_backend.app import create_app

from lean_app_route_service_support import StubService


class ASGITestClient:
    """Synchronous test facade over HTTPX's in-process async ASGI transport.

    The current host's AnyIO blocking portal does not wake its event loop, so
    Starlette TestClient hangs even for a minimal FastAPI app. Downgrading the
    shared test environment was rejected; this keeps the same ASGI boundary
    without relying on a cross-thread portal.
    """

    def __init__(self, app: Any) -> None:
        self.app = app
        self._runner: asyncio.Runner | None = None
        self._lifespan: Any = None

    async def _request(self, method: str, url: str, **kwargs: Any) -> httpx.Response:
        transport = httpx.ASGITransport(app=self.app)
        async with httpx.AsyncClient(
            transport=transport, base_url="http://testserver"
        ) as client:
            return await client.request(method, url, **kwargs)

    def request(self, method: str, url: str, **kwargs: Any) -> httpx.Response:
        if self._runner is not None:
            return self._runner.run(self._request(method, url, **kwargs))
        return asyncio.run(self._request(method, url, **kwargs))

    def get(self, url: str, **kwargs: Any) -> httpx.Response:
        return self.request("GET", url, **kwargs)

    def post(self, url: str, **kwargs: Any) -> httpx.Response:
        return self.request("POST", url, **kwargs)

    def delete(self, url: str, **kwargs: Any) -> httpx.Response:
        return self.request("DELETE", url, **kwargs)

    def __enter__(self) -> Self:
        self._runner = asyncio.Runner()
        self._lifespan = self.app.router.lifespan_context(self.app)
        self._runner.run(self._lifespan.__aenter__())
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        assert self._runner is not None
        try:
            self._runner.run(self._lifespan.__aexit__(exc_type, exc, traceback))
        finally:
            self._runner.close()
            self._runner = None
            self._lifespan = None


def build_test_client(service: StubService) -> ASGITestClient:
    return ASGITestClient(create_app(service))
