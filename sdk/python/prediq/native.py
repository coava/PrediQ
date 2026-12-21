import ctypes as c
import json
import os
from functools import cache
from pathlib import Path
from threading import Lock
from weakref import finalize


class PrediQError(Exception):
    def __init__(self, step=-1, candidate=None, reason=None):
        self.code = type(self).__name__
        self.step = step
        self.candidate = candidate
        super().__init__(f"{self.code} at step {step}" +
                         ("" if candidate is None else f" (candidate {candidate})") +
                         ("" if reason is None else f" ({reason})"))

    def diagnostic(self):
        result = dict(version=2 if self.code == "ProjectionError" else 1, code=self.code, step=self.step)
        if self.candidate is not None:
            result["candidate"] = self.candidate
        return result

    def to_json(self):
        return json.dumps(self.diagnostic())


_CODES = """NoMatch AmbiguousMatch BoundaryNotFound StaleSnapshot StaleScope Timeout PredicateError
InvalidQuery UnsupportedCapability ActionOutcomeUnknown UniqueTargetRequired
SnapshotLimit InvalidSnapshot SnapshotIo SnapshotMismatch InvalidAnswer EvaluationLimit
ProtocolMismatch ProjectionError IoError TransportError WebDriverError Disabled
ClickIntercepted NotVisible NotEditable ClearFailed CdpError InvalidAction ProtocolError
NativeFailure SessionClosed AccessDenied ProviderTimeout ProviderFailure""".split()
__all__ = ["PrediQError", *_CODES]
ERRORS = {code: type(code, (PrediQError,), {}) for code in _CODES}
globals().update(ERRORS)


@cache
def library():
    path = os.getenv("PREDIQ_NATIVE") or Path(__file__).with_name("prediq_native.dll")
    lib = c.CDLL(str(Path(path).resolve(strict=True)))
    ptr = c.c_void_p
    try:
        for name, args, result in [
            ("open", [c.c_int32, c.POINTER(ptr)], ptr),
            ("call", [ptr, c.c_char_p], ptr),
            ("offline", [c.c_char_p], ptr),
            ("close", [ptr], None),
            ("free", [ptr], None),
        ]:
            fn = getattr(lib, f"prediq_{name}_v1")
            fn.argtypes, fn.restype = args, result
    except AttributeError as exc:
        raise ProtocolMismatch() from exc
    return lib


def decode(ptr):
    if not ptr:
        raise NativeFailure()
    try:
        reply = json.loads(c.string_at(ptr))
    finally:
        library().prediq_free_v1(ptr)
    if error := reply.get("error"):
        step = error.get("step", -1)
        # Rust labels a step by kind. Callers expect the zero-based scope index.
        if isinstance(step, dict) and "index" in step:
            step = step["index"]
        raise ERRORS.get(error["code"], NativeFailure)(step, error.get("candidate"))
    return reply["data"]


def offline(op, **fields):
    return decode(library().prediq_offline_v1(json.dumps(dict(op=op, **fields)).encode()))


class Session:
    def __init__(self, headless, driver=None):
        self.lock = Lock()
        self.handle = c.c_void_p()
        if driver is None:
            decode(library().prediq_open_v1(int(headless), c.byref(self.handle)))
        else:
            launch = library().prediq_open_firefox_v1
            launch.argtypes = [c.c_char_p, c.c_int32, c.POINTER(c.c_void_p)]
            launch.restype = c.c_void_p
            path = str(Path(driver).resolve(strict=True)).encode()
            decode(launch(path, int(headless), c.byref(self.handle)))
        self.release = finalize(self, library().prediq_close_v1, self.handle)

    def close(self):
        with self.lock:
            self.release()

    def call(self, op, **fields):
        data = json.dumps(dict(op=op, **fields)).encode()
        with self.lock:
            if not self.release.alive:
                raise SessionClosed()
            result = decode(library().prediq_call_v1(self.handle, data))
        if isinstance(result, dict) and "error" in result:
            raise ERRORS.get(result["error"], NativeFailure)(result.get("step", -1))
        return result
