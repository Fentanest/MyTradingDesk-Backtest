import pytest

from kis_backtest.exceptions import KISError
from kis_backtest.providers.kis.data import KISDataProvider
from kis_backtest.providers.kis.websocket import KISWebSocket


def test_legacy_kis_market_data_provider_fails_before_auth_or_network():
    sentinel_auth = object()
    with pytest.raises(KISError, match="market data is disabled"):
        KISDataProvider(sentinel_auth)


def test_legacy_kis_price_subscription_fails_before_message_creation():
    websocket = object.__new__(KISWebSocket)
    with pytest.raises(KISError, match="market-data WebSocket is disabled"):
        websocket.subscribe_price(["005930"], lambda *_args: None)
