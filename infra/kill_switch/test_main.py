"""Unit tests for the two-stage GCP billing kill-switch."""

from __future__ import annotations

import base64
import json
import sys
import types
import unittest
from pathlib import Path
from typing import Any


# Provide a lightweight stub when running tests outside Cloud Functions runtime.
if "functions_framework" not in sys.modules:
    stub = types.ModuleType("functions_framework")
    stub.cloud_event = lambda fn: fn
    sys.modules["functions_framework"] = stub

sys.path.insert(0, str(Path(__file__).resolve().parent))
import main as kill_switch  # noqa: E402


def _make_pubsub_payload(cost_amount: float, budget_amount: float) -> dict[str, Any]:
    raw = json.dumps(
        {"costAmount": cost_amount, "budgetAmount": budget_amount}
    ).encode("utf-8")
    return {"message": {"data": base64.b64encode(raw).decode("ascii")}}


class FakeGcpClient:
    def __init__(self, bindings: list[dict[str, Any]], billing_enabled: bool = True) -> None:
        self.bindings = bindings
        self.billing_enabled = billing_enabled
        self.calls: list[tuple[str, str, dict[str, Any] | None]] = []

    def __call__(
        self,
        method: str,
        url: str,
        body: dict[str, Any] | None = None,
        headers: dict[str, str] | None = None,
    ) -> dict[str, Any]:
        assert headers and headers.get("Authorization") == "Bearer test-token"
        self.calls.append((method, url, body))
        if url.endswith(":getIamPolicy"):
            return {"etag": "etag-1", "bindings": self.bindings}
        if url.endswith(":setIamPolicy"):
            assert body is not None
            self.bindings = body["policy"]["bindings"]
            return body["policy"]
        if url.endswith("/billingInfo") and method == "GET":
            return {"billingEnabled": self.billing_enabled}
        if url.endswith("/billingInfo") and method == "PUT":
            assert body == {"billingAccountName": ""}
            self.billing_enabled = False
            return {"billingEnabled": False}
        raise AssertionError(f"Unexpected call: {method} {url}")


BASE_ENV = {
    "PROJECT_ID": "example-project",
    "REGION": "us-central1",
    "TARGET_SERVICE_NAME": "ride-atlas-api",
    "SOFT_STOP_RATIO": "0.8",
    "HARD_UNLINK_RATIO": "1.0",
    "UNLINK_BILLING_ENABLED": "true",
}


class BillingKillSwitchTests(unittest.TestCase):
    def test_below_soft_threshold_is_noop(self) -> None:
        client = FakeGcpClient(
            [{"role": "roles/run.invoker", "members": ["allUsers"]}]
        )
        result = kill_switch.process_budget_payload(
            _make_pubsub_payload(5.0, 10.0),
            BASE_ENV,
            http_call=client,
            token_fetcher=lambda: "test-token",
        )
        self.assertEqual(result["status"], "noop")
        self.assertEqual(client.calls, [])

    def test_soft_threshold_removes_public_invokers_without_unlinking(self) -> None:
        client = FakeGcpClient(
            [
                {
                    "role": "roles/run.invoker",
                    "members": ["allUsers", "allAuthenticatedUsers", "user:admin@example.com"],
                },
                {"role": "roles/run.viewer", "members": ["group:ops@example.com"]},
            ]
        )
        result = kill_switch.process_budget_payload(
            _make_pubsub_payload(8.0, 10.0),
            BASE_ENV,
            http_call=client,
            token_fetcher=lambda: "test-token",
        )
        self.assertTrue(result["public_invoker_removed"])
        self.assertFalse(result["billing_unlinked"])
        self.assertTrue(client.billing_enabled)
        self.assertEqual(
            client.bindings,
            [
                {"role": "roles/run.invoker", "members": ["user:admin@example.com"]},
                {"role": "roles/run.viewer", "members": ["group:ops@example.com"]},
            ],
        )

    def test_hard_threshold_removes_public_access_and_unlinks_billing(self) -> None:
        client = FakeGcpClient(
            [{"role": "roles/run.invoker", "members": ["allUsers"]}]
        )
        result = kill_switch.process_budget_payload(
            _make_pubsub_payload(10.0, 10.0),
            BASE_ENV,
            http_call=client,
            token_fetcher=lambda: "test-token",
        )
        self.assertTrue(result["public_invoker_removed"])
        self.assertTrue(result["billing_unlinked"])
        self.assertEqual(client.bindings, [])
        self.assertFalse(client.billing_enabled)

    def test_unlink_disabled_respects_flag_at_100_percent(self) -> None:
        client = FakeGcpClient(
            [{"role": "roles/run.invoker", "members": ["allUsers"]}]
        )
        env = dict(BASE_ENV, UNLINK_BILLING_ENABLED="false")
        result = kill_switch.process_budget_payload(
            _make_pubsub_payload(12.0, 10.0),
            env,
            http_call=client,
            token_fetcher=lambda: "test-token",
        )
        self.assertTrue(result["public_invoker_removed"])
        self.assertFalse(result["billing_unlinked"])
        self.assertTrue(client.billing_enabled)

    def test_idempotent_when_already_locked_and_unlinked(self) -> None:
        client = FakeGcpClient([], billing_enabled=False)
        result = kill_switch.process_budget_payload(
            _make_pubsub_payload(11.0, 10.0),
            BASE_ENV,
            http_call=client,
            token_fetcher=lambda: "test-token",
        )
        self.assertFalse(result["public_invoker_removed"])
        self.assertFalse(result["billing_unlinked"])
        methods = [m for m, _, _ in client.calls]
        self.assertEqual(methods, ["GET", "GET"])

    def test_ignores_malformed_or_zero_budget_payloads(self) -> None:
        client = FakeGcpClient([])
        for bad in (
            None,
            {},
            {"message": {"data": "not-base64!"}},
            _make_pubsub_payload(5.0, 0.0),
        ):
            res = kill_switch.process_budget_payload(
                bad, BASE_ENV, http_call=client, token_fetcher=lambda: "test-token"
            )
            self.assertEqual(res["status"], "ignored")
        self.assertEqual(client.calls, [])


if __name__ == "__main__":
    unittest.main()
