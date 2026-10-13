"""Deprecated KIS market-data compatibility surface.

KIS remains an explicit execution/account provider. Historical bars, quotes and
market-data WebSockets must use the shared store/LS gateway contract, so this
legacy direct client intentionally fails before creating credentials or making
an outbound request.
"""

from ...exceptions import KISError


class KISDataProvider:
    """Fail-closed shim retained only for import compatibility."""

    def __init__(self, *_args, **_kwargs):
        raise KISError(
            "KISDataProvider market data is disabled; use store/LS through the trading API gateway"
        )
