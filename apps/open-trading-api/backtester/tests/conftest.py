"""Backtester host-test thread bridge for restricted validation sandboxes.

The product correctly uses ``asyncio.to_thread`` for blocking Docker and file
operations. In the validation sandbox, worker threads run but the event loop is
not awakened by cross-thread completion callbacks, so even ``to_thread(lambda:
42)`` hangs. Running functions inline was rejected because it would invalidate
the execution-semaphore concurrency test. This bridge keeps real worker threads
and polls only their completion from the event loop.
"""

from __future__ import annotations

import asyncio
from concurrent.futures import ThreadPoolExecutor
import contextvars
from typing import Any, Callable, TypeVar

import pytest


T = TypeVar("T")
_ORIGINAL_TO_THREAD = asyncio.to_thread
_EXECUTOR = ThreadPoolExecutor(thread_name_prefix="backtester-test")


async def _polling_to_thread(
    func: Callable[..., T], /, *args: Any, **kwargs: Any
) -> T:
    context = contextvars.copy_context()
    future = _EXECUTOR.submit(context.run, func, *args, **kwargs)
    try:
        while not future.done():
            await asyncio.sleep(0.001)
    except BaseException:
        future.cancel()
        raise
    return future.result()


asyncio.to_thread = _polling_to_thread


def pytest_sessionfinish(session: pytest.Session, exitstatus: int) -> None:
    del session, exitstatus
    asyncio.to_thread = _ORIGINAL_TO_THREAD
    _EXECUTOR.shutdown(wait=True, cancel_futures=True)
