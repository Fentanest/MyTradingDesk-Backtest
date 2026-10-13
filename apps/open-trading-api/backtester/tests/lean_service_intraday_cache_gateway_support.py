from __future__ import annotations

class CacheOnlyIntradayGateway:
    async def fetch_domestic_intraday_day(self, *_args, **_kwargs):
        raise AssertionError("gateway should not be called when minute cache is present")
