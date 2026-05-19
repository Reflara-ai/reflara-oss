"""Non-blocking event emitter — production-hardened.

The emitter is the bridge between user code (which produces events) and
the Reflara backend (which consumes them). Production behavior:

  1. **Never block the caller.** Events are dropped into a bounded
     in-memory queue; a dedicated background thread with its own event
     loop drains and ships them. User code cost: one dict.put().

  2. **Survive every Python execution context.** Works inside an
     asyncio loop, inside a sync function, inside a thread pool worker,
     or inside another already-running event loop. The classic
     ``asyncio.get_event_loop()`` + ``asyncio.run()`` dance breaks at
     least one of those — we sidestep it by owning the worker loop.

  3. **Survive backend downtime.** If ingest is unreachable:
       - retry with exponential backoff + jitter
       - spool overflow to a local NDJSON buffer (~/.reflara/buffer/)
       - on reconnect, drain the on-disk buffer first (oldest-first)
     Errors never bubble into user code.

  4. **Survive pressure.** Adaptive batching: when queue depth grows,
     batch sizes grow proportionally, up to a cap. Empty steady state
     stays at the small batch for low latency to dashboard.

  5. **Introspectable.** ``get_health()`` returns counters: queue
     depth, dropped events, last successful ship, retry attempts,
     disk-buffered bytes. This is what the UI consumes for the trust
     badge.
"""

from __future__ import annotations

import asyncio
import atexit
import json
import logging
import os
import queue
import random
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import httpx

logger = logging.getLogger("reflara")

# ── Tuning ──────────────────────────────────────────────────────────────
# Steady-state batching: every BATCH_INTERVAL_S, or every BATCH_MIN events
# (whichever first). Under pressure we adaptively grow toward BATCH_MAX.
_BATCH_INTERVAL_S = 0.25
_BATCH_MIN = 64
_BATCH_MAX = 512
# Queue size — bounded so a runaway producer can't OOM the process.
_QUEUE_CAPACITY = 10_000
# HTTP timeouts. Read is generous because ingest endpoints write to Redis
# and may briefly stall under load; connect must be tight or backlog
# accumulates fast.
_HTTP_TIMEOUT = httpx.Timeout(15.0, connect=3.0)
# Backoff after a network failure: base * 2^attempt + jitter, clamped.
_BACKOFF_BASE_S = 0.5
_BACKOFF_MAX_S = 60.0
# Disk-fallback caps. Buffer files are sized so a few hours of typical
# traffic can be parked without filling the user's home volume.
_DISK_BUFFER_MAX_BYTES = 50 * 1024 * 1024
_DISK_BUFFER_FLUSH_BATCH = 256


@dataclass
class EmitterHealth:
    """Snapshot of emitter state, for the dashboard trust badge."""

    configured: bool
    queue_depth: int
    queue_capacity: int
    enqueued: int = 0
    sent: int = 0
    dropped: int = 0
    network_errors: int = 0
    consecutive_failures: int = 0
    last_send_ms: int | None = None
    last_error: str | None = None
    backoff_seconds: float = 0.0
    disk_buffered_bytes: int = 0
    disk_buffered_events: int = 0


@dataclass
class _Counters:
    enqueued: int = 0
    sent: int = 0
    dropped: int = 0
    network_errors: int = 0
    consecutive_failures: int = 0
    last_send_ms: int | None = None
    last_error: str | None = None
    backoff_seconds: float = 0.0
    disk_buffered_bytes: int = 0
    disk_buffered_events: int = 0


class EventEmitter:
    """Process-wide background ingest pipeline.

    Lifecycle:
        configure(...) — set base_url + api_key (called by reflara.init)
        emit(event)    — drop an event in the queue from anywhere
        flush(timeout) — block until queue + disk-buffer drain
        close()        — stop the worker (called by atexit)
        get_health()   — read introspection counters
    """

    def __init__(self) -> None:
        self._configured = False
        self._base_url: str | None = None
        self._api_key: str | None = None
        self._workspace_id: str | None = None
        self._debug = False
        self._buffer_dir: Path | None = None

        self._queue: queue.Queue[dict[str, Any] | None] = queue.Queue(
            maxsize=_QUEUE_CAPACITY
        )
        self._worker: threading.Thread | None = None
        self._stopping = threading.Event()
        self._lock = threading.Lock()
        self._counters = _Counters()

    # ── public API ────────────────────────────────────────────────────

    def configure(
        self,
        *,
        base_url: str,
        api_key: str,
        workspace_id: str | None = None,
        debug: bool = False,
        buffer_dir: str | None = None,
    ) -> None:
        with self._lock:
            self._base_url = base_url.rstrip("/")
            self._api_key = api_key
            self._workspace_id = workspace_id
            self._debug = debug
            if buffer_dir is None:
                buffer_dir = os.environ.get(
                    "REFLARA_BUFFER_DIR",
                    str(Path.home() / ".reflara" / "buffer"),
                )
            self._buffer_dir = Path(buffer_dir)
            try:
                self._buffer_dir.mkdir(parents=True, exist_ok=True)
            except OSError as exc:
                # Don't fail init if the buffer dir isn't writable —
                # drop to memory-only mode and warn in debug.
                if debug:
                    logger.debug("reflara: disk buffer unavailable: %s", exc)
                self._buffer_dir = None

            self._configured = True
            self._counters.disk_buffered_bytes = self._compute_disk_bytes()
            if self._worker is None or not self._worker.is_alive():
                self._stopping.clear()
                self._worker = threading.Thread(
                    target=self._run_worker,
                    name="reflara-emitter",
                    daemon=True,
                )
                self._worker.start()
                atexit.register(self.close)

    def emit(self, event: dict[str, Any]) -> None:
        """Enqueue an event. Never raises, never blocks."""
        if not self._configured:
            return
        try:
            self._queue.put_nowait(event)
            with self._lock:
                self._counters.enqueued += 1
        except queue.Full:
            # Bounded queue is full. Try once to make room by dropping
            # the oldest; if that fails too, accept the drop.
            try:
                self._queue.get_nowait()
                self._queue.put_nowait(event)
            except (queue.Empty, queue.Full):
                pass
            with self._lock:
                self._counters.dropped += 1

    def flush(self, timeout: float = 10.0) -> bool:
        """Block until queue + disk-buffer drain, or timeout. Best-effort."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            with self._lock:
                disk_done = (
                    self._buffer_dir is None
                    or self._counters.disk_buffered_events == 0
                )
            if self._queue.empty() and disk_done:
                return True
            time.sleep(0.05)
        return False

    def close(self) -> None:
        """Stop the worker thread cleanly. Safe to call multiple times."""
        if self._stopping.is_set():
            return
        self._stopping.set()
        try:
            self._queue.put_nowait(None)
        except queue.Full:
            pass
        if self._worker is not None:
            self._worker.join(timeout=3.0)

    def get_health(self) -> EmitterHealth:
        """Read-only snapshot of pipeline state — consumed by the UI."""
        with self._lock:
            return EmitterHealth(
                configured=self._configured,
                queue_depth=self._queue.qsize(),
                queue_capacity=_QUEUE_CAPACITY,
                enqueued=self._counters.enqueued,
                sent=self._counters.sent,
                dropped=self._counters.dropped,
                network_errors=self._counters.network_errors,
                consecutive_failures=self._counters.consecutive_failures,
                last_send_ms=self._counters.last_send_ms,
                last_error=self._counters.last_error,
                backoff_seconds=self._counters.backoff_seconds,
                disk_buffered_bytes=self._counters.disk_buffered_bytes,
                disk_buffered_events=self._counters.disk_buffered_events,
            )

    @property
    def dropped_count(self) -> int:
        return self._counters.dropped

    # ── worker internals ──────────────────────────────────────────────

    def _run_worker(self) -> None:
        loop = asyncio.new_event_loop()
        asyncio.set_event_loop(loop)
        try:
            loop.run_until_complete(self._worker_main())
        finally:
            loop.close()

    async def _worker_main(self) -> None:
        # On startup, count anything already spooled on disk so health
        # reflects reality from the first read.
        self._counters.disk_buffered_events = self._count_disk_events()

        async with httpx.AsyncClient(timeout=_HTTP_TIMEOUT) as http:
            while not self._stopping.is_set():
                # 1) drain disk buffer first — oldest events get priority
                if (
                    self._buffer_dir is not None
                    and self._counters.disk_buffered_events > 0
                    and self._counters.consecutive_failures == 0
                ):
                    drained = await self._drain_disk_batch(http)
                    if drained:
                        continue

                # 2) collect from in-memory queue
                batch = self._collect_batch()
                if not batch:
                    await asyncio.sleep(_BATCH_INTERVAL_S)
                    continue
                await self._send_batch(http, batch)

            # Shutdown drain
            remaining = self._collect_batch(blocking=False, max_size=_BATCH_MAX)
            if remaining:
                try:
                    await self._send_batch(http, remaining)
                except Exception:
                    self._persist_to_disk(remaining)

    def _adaptive_batch_size(self) -> int:
        """Larger batches when the queue is hot; smallest in steady-state."""
        depth = self._queue.qsize()
        if depth <= _BATCH_MIN:
            return _BATCH_MIN
        # Grow linearly with backlog; ceiling at _BATCH_MAX.
        return min(_BATCH_MAX, max(_BATCH_MIN, depth // 2))

    def _collect_batch(
        self, *, blocking: bool = True, max_size: int | None = None
    ) -> list[dict[str, Any]]:
        size = max_size if max_size is not None else self._adaptive_batch_size()
        batch: list[dict[str, Any]] = []
        deadline = time.monotonic() + _BATCH_INTERVAL_S
        while len(batch) < size:
            try:
                if blocking and not batch:
                    item = self._queue.get(timeout=_BATCH_INTERVAL_S)
                else:
                    item = self._queue.get_nowait()
            except queue.Empty:
                break
            if item is None:
                # shutdown sentinel
                return batch
            batch.append(item)
            if time.monotonic() >= deadline:
                break
        return batch

    async def _send_batch(
        self, http: httpx.AsyncClient, events: list[dict[str, Any]]
    ) -> None:
        if not self._base_url or not self._api_key or not events:
            return

        url = f"{self._base_url}/api/v1/ingest/events"
        headers = {
            "X-Reflara-API-Key": self._api_key,
            "Content-Type": "application/json",
            "User-Agent": "reflara-sdk/0.2",
        }
        payload: dict[str, Any] = {"events": events}
        if self._workspace_id:
            payload["workspace_id"] = self._workspace_id

        try:
            resp = await http.post(url, json=payload, headers=headers)
            if resp.status_code < 500:
                # Treat 2xx and 4xx as terminal — don't retry user-error
                # responses (auth, payload), don't loop forever.
                if resp.status_code >= 400 and self._debug:
                    logger.debug(
                        "reflara ingest %s: %s",
                        resp.status_code,
                        resp.text[:256],
                    )
                with self._lock:
                    self._counters.sent += len(events)
                    self._counters.consecutive_failures = 0
                    self._counters.backoff_seconds = 0.0
                    self._counters.last_send_ms = int(time.time() * 1000)
                    self._counters.last_error = None
                return
            # 5xx is retryable — fall through to backoff path.
            raise httpx.HTTPStatusError(
                f"server {resp.status_code}", request=resp.request, response=resp
            )
        except Exception as exc:
            # Network error or 5xx: increment failures, persist to disk,
            # then sleep with backoff before the next worker iteration.
            with self._lock:
                self._counters.network_errors += 1
                self._counters.consecutive_failures += 1
                self._counters.last_error = str(exc)[:256]

            self._persist_to_disk(events)

            backoff = self._compute_backoff(self._counters.consecutive_failures)
            with self._lock:
                self._counters.backoff_seconds = backoff
            if self._debug:
                logger.debug(
                    "reflara ingest failed (attempt %d, backoff %.1fs): %s",
                    self._counters.consecutive_failures,
                    backoff,
                    exc,
                )
            await asyncio.sleep(backoff)

    async def _drain_disk_batch(self, http: httpx.AsyncClient) -> bool:
        """Try to ship one batch out of the on-disk fallback queue.

        Returns True if any work was done (caller should loop), False
        if the buffer was empty.
        """
        if self._buffer_dir is None:
            return False
        try:
            files = sorted(self._buffer_dir.glob("*.ndjson"))
        except OSError:
            return False
        if not files:
            with self._lock:
                self._counters.disk_buffered_bytes = 0
                self._counters.disk_buffered_events = 0
            return False

        target = files[0]
        try:
            lines = target.read_text(encoding="utf-8").splitlines()
        except OSError:
            return False
        if not lines:
            try:
                target.unlink(missing_ok=True)
            except OSError:
                pass
            return True

        batch = []
        keep_lines = []
        for line in lines:
            if not line.strip():
                continue
            if len(batch) < _DISK_BUFFER_FLUSH_BATCH:
                try:
                    batch.append(json.loads(line))
                except json.JSONDecodeError:
                    continue
            else:
                keep_lines.append(line)

        # Ship the batch first. Only rewrite the file on success — so
        # we never lose events to a crash mid-drain.
        try:
            await self._send_batch_raw(http, batch)
        except Exception:
            return True  # caller will sleep via backoff

        try:
            if keep_lines:
                target.write_text("\n".join(keep_lines) + "\n", encoding="utf-8")
            else:
                target.unlink(missing_ok=True)
        except OSError:
            pass

        with self._lock:
            self._counters.disk_buffered_bytes = self._compute_disk_bytes()
            self._counters.disk_buffered_events = self._count_disk_events()
        return True

    async def _send_batch_raw(
        self, http: httpx.AsyncClient, events: list[dict[str, Any]]
    ) -> None:
        """Like _send_batch but raises on failure (used by drain path)."""
        if not self._base_url or not self._api_key or not events:
            return
        url = f"{self._base_url}/api/v1/ingest/events"
        headers = {
            "X-Reflara-API-Key": self._api_key,
            "Content-Type": "application/json",
            "User-Agent": "reflara-sdk/0.2",
        }
        payload: dict[str, Any] = {"events": events}
        if self._workspace_id:
            payload["workspace_id"] = self._workspace_id
        resp = await http.post(url, json=payload, headers=headers)
        if resp.status_code >= 500:
            raise httpx.HTTPStatusError(
                f"server {resp.status_code}", request=resp.request, response=resp
            )
        with self._lock:
            self._counters.sent += len(events)
            self._counters.consecutive_failures = 0
            self._counters.last_send_ms = int(time.time() * 1000)

    def _persist_to_disk(self, events: list[dict[str, Any]]) -> None:
        """Append failed events to today's NDJSON buffer file.

        Bounded by ``_DISK_BUFFER_MAX_BYTES``. Once full, oldest files
        get pruned so the most-recent traffic always lands.
        """
        if self._buffer_dir is None or not events:
            return
        try:
            now = time.gmtime()
            fname = f"{now.tm_year:04d}{now.tm_mon:02d}{now.tm_mday:02d}.ndjson"
            target = self._buffer_dir / fname
            with target.open("a", encoding="utf-8") as f:
                for ev in events:
                    f.write(json.dumps(ev, default=str))
                    f.write("\n")
            self._prune_disk_buffer_if_needed()
            with self._lock:
                self._counters.disk_buffered_bytes = self._compute_disk_bytes()
                self._counters.disk_buffered_events += len(events)
        except OSError as exc:
            if self._debug:
                logger.debug("reflara: disk persist failed: %s", exc)

    def _prune_disk_buffer_if_needed(self) -> None:
        if self._buffer_dir is None:
            return
        total = self._compute_disk_bytes()
        if total <= _DISK_BUFFER_MAX_BYTES:
            return
        try:
            files = sorted(self._buffer_dir.glob("*.ndjson"))
        except OSError:
            return
        # Delete oldest until we're back under cap.
        for f in files:
            try:
                size = f.stat().st_size
                f.unlink()
                total -= size
            except OSError:
                continue
            if total <= _DISK_BUFFER_MAX_BYTES:
                break

    def _compute_disk_bytes(self) -> int:
        if self._buffer_dir is None:
            return 0
        try:
            return sum(f.stat().st_size for f in self._buffer_dir.glob("*.ndjson"))
        except OSError:
            return 0

    def _count_disk_events(self) -> int:
        if self._buffer_dir is None:
            return 0
        try:
            total = 0
            for f in self._buffer_dir.glob("*.ndjson"):
                try:
                    with f.open("rb") as fp:
                        for _ in fp:
                            total += 1
                except OSError:
                    continue
            return total
        except OSError:
            return 0

    @staticmethod
    def _compute_backoff(attempt: int) -> float:
        """Exponential backoff with full jitter, clamped to [base, max]."""
        # Jitter chosen as random_between(0, ideal) — Amazon's full-jitter
        # variant. Smoother than additive jitter under burst failures.
        ideal = min(_BACKOFF_MAX_S, _BACKOFF_BASE_S * (2 ** min(attempt, 16)))
        return random.uniform(_BACKOFF_BASE_S, ideal)


# Process-wide singleton — created lazily by init().
_emitter = EventEmitter()


def get_emitter() -> EventEmitter:
    """Return the process-wide emitter."""
    return _emitter
