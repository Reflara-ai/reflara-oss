"""Async HTTP client for the Reflara API."""

from __future__ import annotations

import asyncio
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from typing import Any
from uuid import UUID

import httpx
import logging

from .types import (
    HealthStatus,
    ProviderObservation,
    RouteDecision,
    RouteRequest,
    RunHandle,
    RuntimeEvent,
    TraceSpan,
)

logger = logging.getLogger(__name__)

_DEFAULT_TIMEOUT = httpx.Timeout(30.0, connect=5.0)


class ReflaraClient:
    """Async client for the Reflara platform.

    Usage::

        async with ReflaraClient("http://localhost:8000", api_key="...") as client:
            decision = await client.route(request)
    """

    def __init__(
        self,
        base_url: str,
        *,
        api_key: str | None = None,
        project_id: UUID | None = None,
        timeout: httpx.Timeout = _DEFAULT_TIMEOUT,
    ) -> None:
        self.base_url = base_url.rstrip("/")
        self.project_id = project_id
        headers: dict[str, str] = {"Content-Type": "application/json"}
        if api_key:
            headers["X-Reflara-API-Key"] = api_key
        self._http = httpx.AsyncClient(
            base_url=self.base_url,
            headers=headers,
            timeout=timeout,
        )

    async def __aenter__(self) -> ReflaraClient:
        return self

    async def __aexit__(self, *_: Any) -> None:
        await self.aclose()

    async def aclose(self) -> None:
        await self._http.aclose()

    # --- health ---

    async def health(self) -> HealthStatus:
        resp = await self._http.get("/health")
        resp.raise_for_status()
        return HealthStatus.model_validate(resp.json())

    # --- orchestration ---

    async def route(self, request: RouteRequest) -> RouteDecision:
        resp = await self._http.post(
            "/api/v1/orchestration/route",
            json=request.model_dump(mode="json"),
        )
        resp.raise_for_status()
        return RouteDecision.model_validate(resp.json())

    async def observe(self, observation: ProviderObservation) -> None:
        resp = await self._http.post(
            "/api/v1/orchestration/providers/observations",
            json=observation.model_dump(mode="json"),
        )
        resp.raise_for_status()

    async def detect_anomalies(self, metric: dict[str, Any]) -> list[dict[str, Any]]:
        resp = await self._http.post("/api/v1/orchestration/anomalies/detect", json=metric)
        resp.raise_for_status()
        return resp.json().get("anomalies", [])

    # --- runtime events ---

    async def push_events(
        self,
        events: list[RuntimeEvent],
        project_id: UUID | None = None,
    ) -> dict[str, Any]:
        pid = project_id or self.project_id
        resp = await self._http.post(
            "/api/v1/runtime/events",
            json={
                "project_id": str(pid) if pid else None,
                "events": [e.model_dump(mode="json") for e in events],
            },
        )
        resp.raise_for_status()
        return resp.json()

    async def get_run_graph(self, run_id: UUID) -> dict[str, Any]:
        resp = await self._http.get(f"/api/v1/runtime/runs/{run_id}/graph")
        resp.raise_for_status()
        return resp.json()

    async def get_run_replay(self, run_id: UUID) -> dict[str, Any]:
        resp = await self._http.get(f"/api/v1/runtime/runs/{run_id}/replay")
        resp.raise_for_status()
        return resp.json()

    async def list_runs(
        self,
        project_id: UUID | None = None,
        status: str | None = None,
        limit: int = 50,
        offset: int = 0,
    ) -> list[dict[str, Any]]:
        pid = project_id or self.project_id
        params: dict[str, Any] = {"limit": limit, "offset": offset}
        if pid:
            params["project_id"] = str(pid)
        if status:
            params["status"] = status
        resp = await self._http.get("/api/v1/runtime/runs", params=params)
        resp.raise_for_status()
        return resp.json()

    async def cancel_run(self, run_id: UUID) -> None:
        resp = await self._http.post(f"/api/v1/runtime/runs/{run_id}/cancel")
        resp.raise_for_status()

    async def complete_run(self, run_id: UUID, summary: dict[str, Any]) -> None:
        resp = await self._http.post(
            f"/api/v1/runtime/runs/{run_id}/complete",
            json={"summary": summary},
        )
        resp.raise_for_status()

    def run_handle(self, run_id: UUID) -> RunHandle:
        return RunHandle(run_id=run_id, client=self)

    # --- traces ---

    async def ingest_trace(self, span: TraceSpan) -> dict[str, Any]:
        resp = await self._http.post(
            "/api/v1/ingest/traces",
            json={
                "project_id": str(span.project_id),
                "traces": [span.model_dump(mode="json")],
            },
        )
        resp.raise_for_status()
        return resp.json()

    # --- topology ---

    async def register_node(self, node_id: str, kind: str, region: str | None = None) -> None:
        resp = await self._http.put(
            f"/api/v1/topology/nodes/{node_id}",
            json={"id": node_id, "kind": kind, "region": region},
        )
        resp.raise_for_status()

    async def heartbeat(self, node_id: str) -> None:
        resp = await self._http.post(f"/api/v1/topology/nodes/{node_id}/heartbeat")
        resp.raise_for_status()

    async def get_topology(self) -> dict[str, Any]:
        resp = await self._http.get("/api/v1/topology/graph")
        resp.raise_for_status()
        return resp.json()

    # --- reliability ---

    async def record_failure(
        self, provider: str, error_kind: str, latency_ms: int
    ) -> None:
        resp = await self._http.post(
            "/api/v1/reliability/failures",
            json={"provider": provider, "error_kind": error_kind, "latency_ms": latency_ms},
        )
        resp.raise_for_status()

    async def record_success(self, provider: str) -> None:
        resp = await self._http.post(
            "/api/v1/reliability/successes",
            json={"provider": provider},
        )
        resp.raise_for_status()

    async def is_quarantined(self, provider: str) -> bool:
        resp = await self._http.get(f"/api/v1/reliability/quarantine/{provider}/check")
        resp.raise_for_status()
        return resp.json().get("quarantined", False)

    # --- metrics ---

    async def get_metrics(self) -> dict[str, Any]:
        resp = await self._http.get("/api/v1/metrics")
        resp.raise_for_status()
        return resp.json()

    # --- streaming (WebSocket) ---

    @asynccontextmanager
    async def stream_run(
        self, run_id: UUID
    ) -> AsyncIterator[asyncio.Queue[dict[str, Any]]]:
        """Async context manager that yields a Queue fed by the run's event stream."""
        import json

        import websockets

        queue: asyncio.Queue[dict[str, Any]] = asyncio.Queue()
        ws_url = self.base_url.replace("http://", "ws://").replace("https://", "wss://")
        uri = f"{ws_url}/api/v1/runtime/runs/{run_id}/stream"

        async def _consume() -> None:
            async with websockets.connect(uri) as ws:  # type: ignore[attr-defined]
                async for raw in ws:
                    try:
                        await queue.put(json.loads(raw))
                    except Exception:
                        pass

        task = asyncio.create_task(_consume())
        try:
            yield queue
        finally:
            task.cancel()
