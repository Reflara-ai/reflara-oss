"""Shared type definitions for the Reflara SDK."""

from __future__ import annotations

from datetime import datetime, timezone
from enum import Enum
from typing import Any
from uuid import UUID, uuid4

from pydantic import BaseModel, Field


class ProviderCandidate(BaseModel):
    provider: str
    model_name: str | None = None
    priority_weight: float = 1.0


class RouteRequest(BaseModel):
    project_id: UUID
    requested_tokens: int = 0
    candidates: list[ProviderCandidate]
    attempt: int = 0
    in_flight: int = 0


class RouteDecision(BaseModel):
    provider: str
    model_name: str | None
    score: float
    reason: str
    native_acceleration: bool = False


class ProviderObservation(BaseModel):
    provider: str
    model_name: str | None = None
    latency_ms: int
    success: bool
    cost_micros: int = 0
    observed_at: datetime = Field(default_factory=lambda: datetime.now(timezone.utc))


class RuntimeEventKind(str, Enum):
    node_started = "node_started"
    node_completed = "node_completed"
    edge_created = "edge_created"
    memory_event = "memory_event"
    context_mutation = "context_mutation"
    checkpoint = "checkpoint"
    failure = "failure"


class RuntimeEvent(BaseModel):
    run_id: UUID = Field(default_factory=uuid4)
    trace_id: UUID | None = None
    sequence: int | None = None
    occurred_at: datetime = Field(default_factory=lambda: datetime.now(timezone.utc))
    event: dict[str, Any]
    causal_parents: list[UUID] = Field(default_factory=list)


class TraceSpan(BaseModel):
    trace_id: UUID = Field(default_factory=uuid4)
    project_id: UUID
    provider: str
    model_name: str
    prompt: str = ""
    response: str = ""
    latency_ms: int = 0
    token_count: int = 0
    status: str = "success"
    error_message: str | None = None
    metadata: dict[str, Any] = Field(default_factory=dict)


class HealthStatus(BaseModel):
    status: str
    database: str
    redis: str
    service: str


class RunHandle:
    """Represents a live execution run with control methods."""

    def __init__(self, run_id: UUID, client: Any) -> None:
        self.run_id = run_id
        self._client = client

    async def cancel(self) -> None:
        await self._client.cancel_run(self.run_id)

    async def complete(self, summary: dict[str, Any] | None = None) -> None:
        await self._client.complete_run(self.run_id, summary or {})

    async def graph(self) -> dict[str, Any]:
        return await self._client.get_run_graph(self.run_id)

    async def replay(self) -> dict[str, Any]:
        return await self._client.get_run_replay(self.run_id)

    def __repr__(self) -> str:
        return f"RunHandle(run_id={self.run_id})"
