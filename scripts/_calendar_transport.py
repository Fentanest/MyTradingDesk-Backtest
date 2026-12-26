"""Shared read-only calendar transport base with redirect refusal and size cap."""

from __future__ import annotations

from http.cookiejar import CookieJar
from urllib.parse import urlencode
from urllib.request import build_opener, HTTPCookieProcessor, HTTPRedirectHandler, Request


class NoRedirect(HTTPRedirectHandler):
    """Refuse every redirect instead of following an unverified location."""

    def __init__(self, message: str = "redirect refused"):
        super().__init__()
        self.message = message

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise ValueError(self.message)


class Transport:
    timeout = 30
    max_bytes = 2_000_000
    redirect_message = "redirect refused"
    size_message = "response size cap"

    def __init__(self):
        self.opener = build_opener(
            HTTPCookieProcessor(CookieJar()), NoRedirect(self.redirect_message)
        )

    def _validate(self, url: str) -> None:
        raise NotImplementedError

    def _prepare(self, url: str, form, headers: dict):
        return url, form, headers

    def __call__(self, url: str, form: dict | None = None) -> bytes:
        self._validate(url)
        headers = {"User-Agent": "Mozilla/5.0"}
        url, form, headers = self._prepare(url, form, headers)
        data = None if form is None else urlencode(form).encode()
        with self.opener.open(Request(url, data, headers), timeout=self.timeout) as response:
            raw = response.read(self.max_bytes + 1)
        if len(raw) > self.max_bytes:
            raise ValueError(self.size_message)
        return raw
