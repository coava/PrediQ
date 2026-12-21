"""Use an existing Selenium driver or WebElement. The caller owns the session."""
from selenium.common.exceptions import (InvalidSessionIdException, NoSuchElementException, NoSuchWindowException,
                                        StaleElementReferenceException, WebDriverException)
from selenium.webdriver.remote.webelement import WebElement
from selenium.webdriver.remote.webdriver import WebDriver
from urllib3.exceptions import HTTPError

from .framework import FrameworkPage, execute
from .native import SessionClosed, StaleScope, StaleSnapshot

_NAVIGATED = ("aborted by navigation", "document unloaded", "execution context was destroyed",
              "cannot find context with specified id")


class _Selenium:
    def __init__(self, source):
        self.frame = None
        if isinstance(source, WebElement):
            self.driver, self.root = source.parent, source
        elif isinstance(source, WebDriver):
            self.driver, self.root = source, None
        else:
            raise TypeError("Expected a Selenium WebDriver or WebElement")

    def call(self, operation, **kwargs):
        def run(script, wire):
            try:
                # ChromeDriver can silently return to the parent after frame removal.
                # Pin the first subframe document in the lookup itself.
                if self.root is not None:
                    return self.driver.execute_script(script, wire, self.root)
                wrapped = ("if(arguments[2] && arguments[2] !== document.documentElement)"
                           " return {error:'StaleScope'}; const result=(function(){" + script +
                           "\n})(arguments[0]); if(window !== top) result.frame=document.documentElement;"
                           " return result;")
                result = self.driver.execute_script(wrapped, wire, None, self.frame)
                if "frame" in result:
                    self.frame = result.pop("frame")
                return result
            except (WebDriverException, HTTPError, OSError) as exc:
                error = self._translate(exc)
                if error is None:
                    raise
                raise error from exc

        return execute(run, operation, **kwargs)

    def _translate(self, exc):
        """Return the PrediQ error for a lifecycle failure, or None to keep the original."""
        if isinstance(exc, StaleElementReferenceException):
            return StaleSnapshot() if self.root is None and self.frame is None else StaleScope()
        if isinstance(exc, NoSuchElementException) and (self.root is not None or self.frame is not None):
            # The driver has selected a different frame or window from the root's.
            # Selenium waits ignore this exception, so it must not escape as is.
            return StaleScope()
        if isinstance(exc, InvalidSessionIdException):
            return SessionClosed()
        if isinstance(exc, NoSuchWindowException):
            return StaleScope() if self._window_open() else SessionClosed()
        if isinstance(exc, WebDriverException):
            message = (exc.msg or "").lower()
            return StaleSnapshot() if any(text in message for text in _NAVIGATED) else None
        # The connection failed. Only a driver process that has ended proves closure.
        process = getattr(getattr(self.driver, "service", None), "process", None)
        return SessionClosed() if process is not None and process.poll() is not None else None

    def _window_open(self):
        # A removed frame and a closed window raise the same Selenium exception.
        # Reading the top-level handle never switches the caller's selection.
        try:
            return bool(self.driver.current_window_handle)
        except (WebDriverException, HTTPError, OSError):
            return False


def prediq(source):
    return FrameworkPage(_Selenium(source))
