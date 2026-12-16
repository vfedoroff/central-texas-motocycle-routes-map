"""Two-stage GCP billing kill-switch triggered by Cloud Billing budget Pub/Sub events."""

from __future__ import annotations

import base64
import json
import logging
import os
from typing import Any, Callable, Mapping
import urllib.error
import urllib.request

import functions_framework

logger = logging.getLogger(__name__)
logger.setLevel(logging.INFO)

METADATA_TOKEN_URL = (
    "http://metadata.google.internal/computeMetadata/v1/"
    "instance/service-accounts/default/token"
)
PUBLIC_INVOKER_MEMBERS = frozenset({"allUsers", "allAuthenticatedUsers"})

HttpCall = Callable[[str, str, dict[str, Any] | None, dict[str, str] | None], dict[str, Any]]
TokenFetcher = Callable[[], str]


def default_http_call(
    method: str,
    url: str,
    body: dict[str, Any] | None = None,
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    """Perform an HTTP JSON request using only Python stdlib."""
    req_headers = dict(headers or {})
    data: bytes | None = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")

    req = urllib.request.Request(url, data=data, headers=req_headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            raw = resp.read().decode("utf-8").strip()
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as exc:
        raise RuntimeError(f"HTTP {exc.code} calling {method} {url}") from exc


def fetch_metadata_token(http_call: HttpCall = default_http_call) -> str:
    """Fetch a short-lived OAuth2 access token from the GCE metadata server."""
    resp = http_call(
        "GET",
        METADATA_TOKEN_URL,
        None,
        {"Metadata-Flavor": "Google"},
    )
    token = resp.get("access_token", "")
    if not token:
        raise RuntimeError("Metadata server response did not include an access_token")
    return token


def _parse_bool(value: str | None, default: bool) -> bool:
    if value is None or not value.strip():
        return default
    return value.strip().lower() in {"1", "true", "yes", "on"}


def _decode_budget_notification(payload: Any) -> dict[str, Any] | None:
    if not isinstance(payload, Mapping):
        return None
    message = payload.get("message")
    if isinstance(message, Mapping) and "data" in message:
        encoded = message.get("data")
        if not isinstance(encoded, str) or not encoded.strip():
            return None
        try:
            decoded_bytes = base64.b64decode(encoded, validate=True)
            decoded = json.loads(decoded_bytes.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            return None
        return decoded if isinstance(decoded, dict) else None
    if "costAmount" in payload or "budgetAmount" in payload:
        return dict(payload)
    return None


def _strip_public_invokers(policy: Mapping[str, Any]) -> tuple[dict[str, Any], bool]:
    updated_bindings: list[dict[str, Any]] = []
    changed = False

    for binding in policy.get("bindings", []):
        if not isinstance(binding, Mapping):
            continue
        role = binding.get("role")
        members = list(binding.get("members", []))
        if role == "roles/run.invoker":
            filtered = [m for m in members if m not in PUBLIC_INVOKER_MEMBERS]
            if len(filtered) != len(members):
                changed = True
            if not filtered:
                continue
            updated_binding = dict(binding)
            updated_binding["members"] = filtered
            updated_bindings.append(updated_binding)
        else:
            updated_bindings.append(dict(binding))

    updated_policy = dict(policy)
    updated_policy["bindings"] = updated_bindings
    return updated_policy, changed


def process_budget_payload(
    payload: Any,
    env: Mapping[str, str],
    http_call: HttpCall = default_http_call,
    token_fetcher: TokenFetcher | None = None,
) -> dict[str, Any]:
    """Evaluate a Pub/Sub billing notification and enforce soft-stop / hard-unlink stages."""
    notification = _decode_budget_notification(payload)
    if notification is None:
        logger.warning("Ignoring malformed or empty billing Pub/Sub payload")
        return {"status": "ignored", "reason": "invalid_payload"}

    try:
        cost_amount = float(notification["costAmount"])
        budget_amount = float(notification["budgetAmount"])
    except (KeyError, TypeError, ValueError):
        logger.warning("Ignoring billing payload missing numeric costAmount/budgetAmount")
        return {"status": "ignored", "reason": "missing_amounts"}

    if budget_amount <= 0 or cost_amount < 0:
        logger.warning("Ignoring billing payload with non-positive budgetAmount")
        return {"status": "ignored", "reason": "invalid_amounts"}

    project_id = env.get("PROJECT_ID", "").strip()
    region = env.get("REGION", "").strip()
    service_name = env.get("TARGET_SERVICE_NAME", "").strip()
    if not project_id or not region or not service_name:
        raise ValueError("PROJECT_ID, REGION, and TARGET_SERVICE_NAME must be configured")

    soft_ratio = float(env.get("SOFT_STOP_RATIO", "0.8"))
    hard_ratio = float(env.get("HARD_UNLINK_RATIO", "1.0"))
    unlink_enabled = _parse_bool(env.get("UNLINK_BILLING_ENABLED"), default=True)

    ratio = cost_amount / budget_amount
    if ratio < soft_ratio:
        logger.info("Budget ratio %.3f below soft-stop %.3f; no action taken", ratio, soft_ratio)
        return {"status": "noop", "ratio": ratio}

    fetcher = token_fetcher or (lambda: fetch_metadata_token(http_call))
    access_token = fetcher()
    auth_headers = {"Authorization": f"Bearer {access_token}"}

    # Stage 1: remove unauthenticated Cloud Run public access while keeping service deployed.
    service_iam_base = (
        f"https://run.googleapis.com/v2/projects/{project_id}"
        f"/locations/{region}/services/{service_name}"
    )
    current_policy = http_call("GET", f"{service_iam_base}:getIamPolicy", None, auth_headers)
    updated_policy, iam_changed = _strip_public_invokers(current_policy)
    if iam_changed:
        http_call(
            "POST",
            f"{service_iam_base}:setIamPolicy",
            {"policy": updated_policy},
            auth_headers,
        )
        logger.warning("Soft-stop triggered (ratio=%.3f): removed public invoker bindings", ratio)
    else:
        logger.info("Soft-stop checked (ratio=%.3f): service already private", ratio)

    # Stage 2: unlink billing account from the project when budget hits hard threshold.
    billing_unlinked = False
    if unlink_enabled and ratio >= hard_ratio:
        billing_url = f"https://cloudbilling.googleapis.com/v1/projects/{project_id}/billingInfo"
        billing_info = http_call("GET", billing_url, None, auth_headers)
        if billing_info.get("billingEnabled"):
            http_call("PUT", billing_url, {"billingAccountName": ""}, auth_headers)
            billing_unlinked = True
            logger.error("Hard kill-switch triggered (ratio=%.3f): unlinked project billing", ratio)
        else:
            logger.info("Hard kill-switch checked (ratio=%.3f): billing already disabled", ratio)

    return {
        "status": "enforced",
        "ratio": ratio,
        "public_invoker_removed": iam_changed,
        "billing_unlinked": billing_unlinked,
    }


@functions_framework.cloud_event
def handle_billing_alert(cloud_event: Any) -> None:
    """Cloud Functions Gen 2 Pub/Sub CloudEvent entrypoint."""
    process_budget_payload(
        payload=getattr(cloud_event, "data", None),
        env=os.environ,
    )
