from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]


def _repository_relative_parts(path: Path) -> tuple[str, ...]:
    """Return only repository-owned path segments, excluding worktree parents."""
    return path.relative_to(ROOT).parts


def _compose() -> dict:
    return yaml.safe_load((ROOT / "docker-compose.yml").read_text(encoding="utf-8"))


def test_all_active_ls_rest_callers_use_v2_and_docker_secret():
    compose = _compose()
    services = compose["services"]
    assert (
        "/v1/acquire"
        not in (ROOT / "apps/open-trading-api/ls-coordinator/main.go").read_text()
    )
    assert (
        "/v1/report"
        not in (ROOT / "apps/open-trading-api/ls-coordinator/main.go").read_text()
    )

    caller_secrets = {
        "api-gateway": "ls_coordinator_api_gateway",
        "core-engine": "ls_coordinator_core_engine",
    }
    for name, secret_name in caller_secrets.items():
        service = services[name]
        assert (
            service["environment"]["LS_COORDINATOR_URL"] == "http://ls-coordinator:2996"
        )
        assert (
            service["environment"]["LS_COORDINATOR_AUTH_SECRET_FILE"]
            == f"/run/secrets/{secret_name}"
        )
        expected_secrets = (
            {secret_name, "ls_coordinator_ingestion"}
            if name == "core-engine"
            else {secret_name}
        )
        assert set(service["secrets"]) == expected_secrets
        expected_condition = (
            "service_started"
            if name in {"core-engine", "ls-market-feed"}
            else "service_healthy"
        )
        assert (
            service["depends_on"]["ls-coordinator"]["condition"] == expected_condition
        )

    auth_map = services["ls-coordinator"]["environment"]["LS_COORDINATOR_AUTH_KEYS"]
    principal_secrets = {
        **caller_secrets,
        "ingestion": "ls_coordinator_ingestion",
    }
    secret_files = {
        "api-gateway": "ls-coordinator-api-gateway.key",
        "core-engine": "ls-coordinator-core-engine.key",
        "ingestion": "ls-coordinator-ingestion.key",
    }
    for principal, secret_name in principal_secrets.items():
        assert f"{principal}=/run/secrets/{secret_name}" in auth_map
        assert secret_name in services["ls-coordinator"]["secrets"]
        assert compose["secrets"][secret_name]["file"].endswith(secret_files[principal])

    core = services["core-engine"]
    assert core["environment"]["LS_COORDINATOR_INGESTION_AUTH_SECRET_FILE"] == (
        "/run/secrets/ls_coordinator_ingestion"
    )
    assert "ls_coordinator_ingestion" in core["secrets"]


def test_only_central_egress_receives_ls_rest_credentials():
    services = _compose()["services"]
    assert services["ls-coordinator"]["environment"]["LS_COORDINATOR_CREDENTIALS_DIR"] == "/run/credentials/ls-coordinator"
    for name, service in services.items():
        env = service.get("environment", {})
        assert "LS_PROD_APP" not in env and "LS_PROD_SEC" not in env, name
        assert not any(key.startswith("LS_WS_APP_") or key.startswith("LS_WS_SEC_") for key in env), name


def test_runtime_secret_gate_checks_active_containers_without_printing_values():
    gate = (ROOT / "scripts/verify-ls-egress-runtime.sh").read_text()
    assert "docker ps -q" in gate
    assert "docker compose config --services" not in gate
    assert "coordinator_id" in gate
    assert "container != owner" in gate
    assert "{{json .Mounts}}" in gate
    assert 'mount.get("RW") is not False' in gate
    assert "LS credentials mounted by non-owner" in gate
    assert "--filter label=com.docker.compose.project=mtd-backtest" in gate
    assert "org.opencontainers.image.revision" in gate
    assert 'echo "$app"' not in gate
    assert 'echo "$secret"' not in gate


def test_deployment_tree_has_one_ls_rest_domain_and_credential_owner():
    """확장자별 repo-wide 재귀 gate; generated/vendor/data는 배포 소스가 아니어서 제외한다."""
    extensions = {".go", ".rs", ".py", ".sh", ".yaml", ".yml"}
    excluded_parts = {
        ".git",
        ".worktrees",
        "data",
        "docs",
        "node_modules",
        "target",
        "vendor",
        "examples_llm",
        "examples_user",
        "examples_ws",
    }
    sources = [
        path
        for path in ROOT.rglob("*")
        if path.is_file()
        and path.suffix in extensions
        and not excluded_parts.intersection(_repository_relative_parts(path))
    ]
    rest_domain_owners = set()
    credential_owners = set()
    ws_credential_owners = set()
    for path in sources:
        text = path.read_text(encoding="utf-8", errors="ignore")
        relative = path.relative_to(ROOT).as_posix()
        if "openapi.ls-sec.co.kr:8080" in text:
            rest_domain_owners.add(relative)
        if "LS_PROD_APP" in text or "LS_PROD_SEC" in text:
            credential_owners.add(relative)
        if "LS_WS_APP_" in text or "LS_WS_SEC_" in text:
            ws_credential_owners.add(relative)

    assert rest_domain_owners == {
        "apps/open-trading-api/ls-coordinator/egress.go",
        "docker-compose.yml",
        "tests/architecture/ls_coordinator_contracts.py",
    }
    assert credential_owners == {
        # P5-s mock constructor test clears keys; it never reads a real credential.
        "apps/open-trading-api/ls-coordinator/candle_startup_test.go",
        "apps/open-trading-api/ls-coordinator/egress.go",
        "apps/open-trading-api/ls-coordinator/egress_test.go",
        # Fixed public key-name inventory, no credential value consumer.
        "scripts/verify-env-contracts.py",
        # DEPLOY-KEYS tests write synthetic .env keys; they never read a real credential.
        "tests/architecture/compose_contracts.py",
        "tests/architecture/ls_coordinator_contracts.py",
        "tests/architecture/mk4_kis_pool_contracts.py",
    }
    # MK-1 numbered keys serve WS and the closed REST chart pool under one owner.
    assert ws_credential_owners == {
        "apps/open-trading-api/ls-coordinator/collection_credentials.go",
        "apps/open-trading-api/ls-coordinator/collection_credentials_loader_test.go",
        "apps/open-trading-api/ls-coordinator/key_pool_test.go",
        "tests/architecture/ls_coordinator_contracts.py",
    }


def test_rust_gateway_feed_and_host_tools_submit_only_logical_v2_requests():
    rust_rest = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/ls_rest.rs"
    ).read_text()
    rust_coord = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/ls_coordinator.rs"
    ).read_text()
    gateway = (
        ROOT / "apps/open-trading-api/api-gateway-go/ls/coordinator.go"
    ).read_text()
    host = (ROOT / "scripts/ls_request_coordinator.py").read_text()

    assert "request.send().await" not in rust_rest
    assert "/v2/execute" in rust_coord
    assert '"/v2/execute"' in gateway
    assert '"/v2/execute"' in host
    for source in (rust_rest, gateway, host):
        assert "LS_PROD_APP" not in source
        assert "LS_PROD_SEC" not in source


def test_no_hidden_default_call_count_terminates_ls_jobs():
    routes = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/store_routes.rs"
    ).read_text()
    store = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs"
    ).read_text()
    main = (ROOT / "apps/open-trading-api/core-engine-rust/src/main.rs").read_text()
    nightly = (ROOT / "scripts/run-nightly-candle-repairs.sh").read_text()
    f4 = (ROOT / "scripts/repair-f4-nxt-minute-gaps.py").read_text()
    w2 = (ROOT / "scripts/repair-w2-minute-gaps.py").read_text()
    keepalive = (ROOT / "scripts/us-backfill-keepalive.sh").read_text()
    env_example = (ROOT / ".env.example").read_text()

    assert "unwrap_or(600)" not in routes
    assert "max_calls.unwrap_or(400)" not in routes
    assert 'env_u32("US_CANDLE_UPDATE_RUNAWAY_MAX_CALLS", 2_000)' not in store
    assert 'env_u32("US_CANDLE_DEEPEN_RUNAWAY_MAX_CALLS", 10_000)' not in store
    assert "pub const NO_CALL_GUARD: u32 = 0;" in store
    assert "NO_CALL_GUARD: u32 = u32::MAX" not in store
    assert "us_update_checkpoint.budget_max == 0" not in main
    assert "let max_calls = us_update_checkpoint.budget_max;" in main
    assert "REPAIR_RUNAWAY_MAX_CALLS" not in nightly
    assert '"--max-calls"' not in nightly
    for worker in (f4, w2):
        assert "기본값은 plan 작업 수" not in worker
        assert "생략 시 call-count 제한 없음" in worker
        assert "max_calls = args.max_calls" in worker
    assert "max_calls=$BUDGET" not in keepalive
    assert "max_calls=$MINUTE_BUDGET" not in keepalive
    assert "US_CANDLE_UPDATE_RUNAWAY_MAX_CALLS=" not in env_example
    assert "US_CANDLE_DEEPEN_RUNAWAY_MAX_CALLS=" not in env_example


def test_t8412_is_repo_wide_allowlisted_to_w2_closeout_only():
    """신규 KRX-only capability는 확장자별 repo-wide 최소 허용목록으로 잠근다."""
    extensions = {".go", ".rs", ".py", ".sh", ".yaml", ".yml"}
    excluded_parts = {
        ".git",
        ".worktrees",
        "data",
        "docs",
        "node_modules",
        "target",
        "vendor",
        "examples_llm",
        "examples_user",
        "examples_ws",
    }
    owners = {
        path.relative_to(ROOT).as_posix()
        for path in ROOT.rglob("*")
        if path.is_file()
        and path.suffix in extensions
        and not excluded_parts.intersection(_repository_relative_parts(path))
        and "t8412" in path.read_text(encoding="utf-8", errors="ignore")
    }
    assert owners == {
        # P5-s fixed startup inventory; existing W2 caller restriction is unchanged.
        "tests/architecture/candle_startup_contracts.py",
        "apps/open-trading-api/ls-coordinator/coordinator.go",
        "apps/open-trading-api/ls-coordinator/coordinator_test.go",
        "apps/open-trading-api/ls-coordinator/egress.go",
        "apps/open-trading-api/ls-coordinator/egress_test.go",
        # MK-1 exact chart policy and its mock boundary tests; caller admission stays W2.
        "apps/open-trading-api/ls-coordinator/key_pool.go",
        "apps/open-trading-api/ls-coordinator/key_pool_test.go",
        "scripts/repair-w2-minute-gaps.py",
        "tests/architecture/ls_coordinator_contracts.py",
    }


def test_repair_caller_tr_matrix_and_executable_entrypoints_are_exact():
    egress = (ROOT / "apps/open-trading-api/ls-coordinator/egress.go").read_text()
    matrix = re.search(
        r"var repairTRAllowlist = map\[string\]map\[string\]struct\{\}\{(.*?)\n\}",
        egress,
        re.S,
    )
    assert matrix is not None
    assert set(re.findall(r'"(repair-[^"]+)": \{([^}]*)\}', matrix.group(1))) == {
        ("repair-f4", '"t8452": {'),
        ("repair-w2", '"t8412": {'),
    }
    assert '"repair-w2": {"t8412": {}, "t8452": {}}' in matrix.group(0)
    assert 'case "ls-socket-probe", "ls-investor-trkey-verify"' in egress
    assert "LS probe caller may request only /v2/ws-token" in egress
    assert '"us-backfill"' not in egress

    extensions = {".go", ".rs", ".py", ".sh", ".yaml", ".yml"}
    excluded_parts = {
        ".git",
        ".worktrees",
        "data",
        "docs",
        "node_modules",
        "target",
        "vendor",
        "examples_llm",
        "examples_user",
        "examples_ws",
        "tests",
    }
    direct_pattern = re.compile(
        r'(?:Coordinator\(|caller=)"(?:repair-(?:f1|f4|w2|f6)|us-backfill|ls-socket-probe|ls-investor-trkey-verify)"'
    )
    owners = {
        path.relative_to(ROOT).as_posix()
        for path in ROOT.rglob("*")
        if path.is_file()
        and path.suffix in extensions
        and not excluded_parts.intersection(_repository_relative_parts(path))
        and direct_pattern.search(path.read_text(encoding="utf-8", errors="ignore"))
    }
    assert owners == {
        "scripts/repair-f4-nxt-minute-gaps.py",
    }

    w2 = (ROOT / "scripts/repair-w2-minute-gaps.py").read_text()
    assert 'caller: str = "repair-w2"' in w2


def test_us_backfill_renderer_treats_null_budget_as_zero_calls():
    result = subprocess.run(
        [sys.executable, str(ROOT / "scripts/_us_backfill_render.py")],
        input=json.dumps(
            {
                "done": 0,
                "total": 0,
                "running": False,
                "errors": 0,
                "budget_max": None,
                "budget_left": None,
            }
        ),
        text=True,
        capture_output=True,
        check=True,
    )
    assert "LS 호출 0회" in result.stdout


def test_central_egress_owns_order_safety_readiness_and_wait_metrics():
    egress = (ROOT / "apps/open-trading-api/ls-coordinator/egress.go").read_text()
    coordinator = (
        ROOT / "apps/open-trading-api/ls-coordinator/coordinator.go"
    ).read_text()
    main = (ROOT / "apps/open-trading-api/ls-coordinator/main.go").read_text()
    assert "restoreUnresolvedOrders" not in egress
    assert "send_started" in egress and "AppendTransportTerminal" in egress
    assert "coordinator.Ready()" in egress
    assert "queue_wait_milliseconds" in coordinator
    assert "broker_wait_milliseconds" in coordinator
    assert "watchdog terminating unhealthy process" in main


def test_ls_network_enforcement_has_narrow_ports_refresh_and_rollback():
    firewall = (ROOT / "scripts/enforce-ls-egress-firewall.sh").read_text()
    nightly = (ROOT / "scripts/run-nightly-candle-repairs.sh").read_text()
    gate = (ROOT / "apps/open-trading-api/ls-coordinator/firewall_state.go").read_text()
    bootstrap = (
        ROOT / "ops/systemd/mytradingdesk-backtest-ls-egress-bootstrap.service"
    ).read_text()
    service = (ROOT / "ops/systemd/mytradingdesk-backtest-ls-egress-refresh.service").read_text()
    timer = (ROOT / "ops/systemd/mytradingdesk-backtest-ls-egress-refresh.timer").read_text()
    alert = (ROOT / "ops/systemd/mytradingdesk-backtest-ls-egress-alert@.service").read_text()
    environment = _compose()["services"]["ls-coordinator"]["environment"]

    script_fingerprint = re.search(
        r'EXPECTED_POLICY_FINGERPRINT="([0-9a-f]{64})"', firewall
    )
    source_fingerprint = re.search(
        r'EXPECTED_POLICY_SOURCE_FINGERPRINT="([0-9a-f]{64})"', firewall
    )
    reader_fingerprint = re.search(
        r'expectedFirewallPolicyFingerprint = "([0-9a-f]{64})"', gate
    )
    inventory_script_fingerprint = re.search(
        r'EXPECTED_ENDPOINT_INVENTORY_FINGERPRINT="([0-9a-f]{64})"', firewall
    )
    inventory_nightly_fingerprint = re.search(
        r'EXPECTED_ENDPOINT_INVENTORY_FINGERPRINT="([0-9a-f]{64})"', nightly
    )
    inventory_reader_fingerprint = re.search(
        r'expectedEndpointInventoryFingerprint = "([0-9a-f]{64})"', gate
    )
    assert script_fingerprint and source_fingerprint and reader_fingerprint
    assert script_fingerprint.group(1) == reader_fingerprint.group(1)
    assert hashlib.sha256((ROOT / "tests/fixtures/ls-egress-backtest-policy.json").read_bytes()).hexdigest() == script_fingerprint.group(1)
    source_match = re.search(
        r"^  # MTD_POLICY_SOURCE_BEGIN\n(.*?)^  # MTD_POLICY_SOURCE_END$",
        firewall,
        re.MULTILINE | re.DOTALL,
    )
    assert source_match
    assert hashlib.sha256(
        source_match.group(1).encode()
    ).hexdigest() == source_fingerprint.group(1)
    inventory_path = ROOT / "ops/ls-egress-endpoints.json"
    inventory = json.loads(inventory_path.read_text())
    calculated_inventory_fingerprint = hashlib.sha256(
        inventory_path.read_bytes()
    ).hexdigest()
    assert (
        inventory_script_fingerprint
        and inventory_nightly_fingerprint
        and inventory_reader_fingerprint
    )
    assert calculated_inventory_fingerprint == inventory_script_fingerprint.group(1)
    assert calculated_inventory_fingerprint == inventory_nightly_fingerprint.group(1)
    assert calculated_inventory_fingerprint == inventory_reader_fingerprint.group(1)
    assert inventory["maximum_destination_addresses"] <= 8
    assert inventory["callers"] == {
        "rest:8080": ["ls-coordinator"],
        "ws:9443": ["ls-coordinator"],
    }
    assert all(
        sorted(item["capabilities"]) == ["rest:8080", "ws:9443"]
        for item in inventory["destinations"]
    )

    assert "resolve_ipv4_addresses openapi.ls-sec.co.kr" in firewall
    assert "openapi.koreainvestment.com" in firewall
    assert "DNS_RETRY_ATTEMPTS" in firewall
    assert "CONTAINER_RETRY_ATTEMPTS" in firewall
    assert "resolve_container_identities_with_retry" in firewall
    assert "resolve_state_file" in firewall
    assert 'eq .Destination "/app/data"' in firewall
    assert (
        "running ls-coordinator must expose exactly one writable regular bind"
        in firewall
    )
    assert "preserving verified allowlist and original freshness stamp" in firewall
    assert "existing_verified_allowlist=true" in firewall
    assert "deny_first_waiting_for_container_identity" in firewall
    assert "container_ip ls-coordinator" in firewall
    assert "ls-market-feed" not in firewall
    assert "container_ip core-engine" not in firewall
    assert 'TABLE_NAME="mtd_backtest_ls_egress"' in firewall
    assert 'iifname != "$BRIDGE_NAME"' in firewall
    assert 'add chain inet $TABLE_NAME output' not in firewall
    assert "mtd-backtest-ls-egress-firewall.state.json" in firewall
    assert 'MODE" = "--dry-run"' in firewall
    assert 'MODE" = "--rollback"' in firewall
    assert "ip daddr @ls_ipv4 tcp dport 8080 ip saddr @rest_sources" in firewall
    assert "ip daddr @ls_ipv4 tcp dport 9443 ip saddr @ws_sources" in firewall
    assert "MTD preserve forwarded local IPv4" in firewall
    assert "MTD LS REST deny new destination" in firewall
    assert "MTD LS WS deny new destination" in firewall
    assert "MTD preserve independent KIS REST 9443" in firewall
    assert "MTD host LS port deny new destination" not in firewall
    assert "dport 443" not in firewall
    assert "write_state blocked" in firewall
    assert "write_state ready" in firewall
    assert 'chgrp "$STATE_FILE_GID"' in firewall
    assert "/proc/sys/kernel/random/boot_id" in firewall
    assert "EXPECTED_POLICY_FINGERPRINT" in firewall
    assert "normalized_static_policy" in firewall
    assert "verify_applied_policy" in firewall
    assert "policy_source_fingerprint" in firewall
    assert "--check is enforcing" in firewall
    assert "apply_exact_sets" in firewall
    assert "policy_rebuild_required" in firewall
    assert "preserving the last verified non-overlapping KIS set" in firewall
    assert "broker_dns_overlap" in firewall
    assert "HARD_MAX_LS_DESTINATION_ADDRESSES=8" in firewall
    assert "CONFIGURED_MAX_LS_DESTINATION_ADDRESSES" in firewall
    assert "endpoint_inventory_fingerprint" in firewall
    assert "current_ls_dns_addresses" in firewall
    assert "missing_source_roles" in firewall
    assert "unapproved_ls_endpoint" in firewall
    assert "mtd-backtest-ls-egress-unknown-endpoints.jsonl" in firewall
    assert "acquire_operation_lock" in firewall
    assert "verify_current_ls_dns_is_approved" in firewall
    assert "rest_source:$rest_source" in firewall
    assert "policy_fingerprint:$policy_fingerprint" in firewall
    assert "ls_addresses:$ls_addresses" in firewall
    assert "kis_addresses:$kis_addresses" in firewall
    assert "rest_sources:$rest_sources" in firewall
    assert "ws_sources:$ws_sources" in firewall
    assert "expectedFirewallPolicyFingerprint" in gate
    assert "expectedEndpointInventoryFingerprint" in gate
    assert "addressSetContainsAll" in gate
    assert "validSortedUniqueIPv4" in gate
    assert "addressSetsOverlap" in gate
    assert "different host boot" in gate
    assert "different coordinator container" in gate
    assert "firewall state is stale" in gate
    assert environment["LS_EGRESS_FIREWALL_STATE_REQUIRED"] == "true"
    assert environment["LS_EGRESS_FIREWALL_STATE_MAX_AGE_SECONDS"] == "180"
    assert "validate_ls_egress_preflight" in nightly
    assert nightly.index("validate_ls_egress_preflight ||") < nightly.index(
        'status:"running"'
    )
    assert '"$FIREWALL_SCRIPT" --check' in nightly
    assert "/health/ready" in nightly
    assert "Before=docker.service" in bootstrap
    assert "After=local-fs.target nftables.service ufw.service" in bootstrap
    assert "--bootstrap" in bootstrap
    assert "WantedBy=sysinit.target" in bootstrap
    assert "Requires=mytradingdesk-backtest-ls-egress-bootstrap.service" in service
    assert "--apply" in service
    assert "Environment=LS_EGRESS_FIREWALL_STATE_GID=1000" in service
    assert "TimeoutStartSec=45s" in service
    assert "Restart=on-failure" in service
    assert "RestartSec=5s" in service
    assert "StartLimitBurst=6" in service
    assert "OnFailure=mytradingdesk-backtest-ls-egress-alert@%n.service" in service
    assert "coordinator remains fail-closed" in alert
    assert "OnActiveSec=1s" in timer
    assert "OnUnitActiveSec=60s" in timer
    assert "Persistent=true" not in timer


def test_ls_ws_and_rest_pool_keys_reach_only_the_coordinator():
    services = yaml.safe_load((ROOT / "docker-compose.yml").read_text(encoding="utf-8"))["services"]
    for name, service in services.items():
        env = service.get("environment") or {}
        for n in (1, 2, 3):
            for field in ("APP", "SEC"):
                key = f"LS_WS_{field}_{n}"
                assert env.get(key, "") == "", (name, key)
    assert services["ls-coordinator"]["environment"]["LS_COORDINATOR_CREDENTIALS_DIR"] == "/run/credentials/ls-coordinator"



def test_kis_realtime_keys_feed_and_mk4_gateway_owner_files():
    """F1 B/MK-4: KIS 구독 키는 피드 환경, #2는 gateway owner 파일로도 받는다. 주문 키는 9/24 사용자 결정으로 한투 #1 구독을 겸해
    피드가 KIS_ORDER_APP/SEC 로 받되, 실시간 approval 발급 밖에서는 쓰지 않는다."""
    services = yaml.safe_load((ROOT / "docker-compose.yml").read_text(encoding="utf-8"))["services"]
    for name, service in services.items():
        env = service.get("environment") or {}
        for n in (1, 2, 3):
            for field in ("APP", "SEC"):
                key = f"KIS_WS_{field}_{n}"
                if name == "ls-market-feed":
                    assert env.get(key) == "${%s:-}" % key, (name, key)
                elif "env_file" in service:
                    # env_file(.env) 서비스는 빈 값으로 덮어야 키가 새지 않는다.
                    assert env.get(key) == "", (name, key)
                else:
                    assert env.get(key, "") == "", (name, key)
    for name, service in services.items():
        if name != "ls-market-feed":
            env = service.get("environment") or {}
            assert "KIS_ORDER_SEC" not in env or env["KIS_ORDER_SEC"] == "", name


def test_runtime_owner_mount_regression_with_mock_docker(tmp_path, monkeypatch):
    """Review B4: non-owner RW passed the old destination/false substring gate."""
    import os

    mock_bin = tmp_path / "bin"
    mock_bin.mkdir()
    docker = mock_bin / "docker"
    docker.write_text('''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
if args[:5] == ["compose", "-p", "mtd-backtest", "ps", "-q"]:
    print("coordinator")
elif args == ["ps", "-q", "--filter", "label=com.docker.compose.project=mtd-backtest"]:
    print("coordinator\\ncore")
elif args[:2] == ["inspect", "-f"]:
    template, target = args[2:]
    if template == "{{.Id}}": print(target)
    elif template == "{{json .Mounts}}": print(json.dumps(json.loads(os.environ["MOCK_MOUNTS"])[target]))
    else: sys.exit(99)
else: sys.exit(98)
''')
    docker.chmod(0o755)
    monkeypatch.setenv("PATH", str(mock_bin) + os.pathsep + os.environ["PATH"])
    credential_source = str(ROOT / "data/secrets/ls-coordinator/credentials")
    owner = {"Type": "bind", "Source": credential_source, "Destination": "/run/credentials/ls-coordinator", "RW": False}
    scenarios = [
        ({"coordinator": [owner], "core": []}, 0),
        ({"coordinator": [owner], "core": [{**owner, "RW": True}]}, 5),
        ({"coordinator": [owner], "core": [owner]}, 5),
        ({"coordinator": [owner], "core": [{**owner, "Destination": "/elsewhere"}]}, 5),
        ({"coordinator": [{**owner, "RW": True}], "core": []}, 5),
        ({"coordinator": [{**owner, "Source": str(tmp_path / "wrong-source")}], "core": []}, 5),
    ]
    for mounts, expected in scenarios:
        monkeypatch.setenv("MOCK_MOUNTS", json.dumps(mounts))
        result = subprocess.run(["bash", str(ROOT / "scripts/verify-ls-egress-runtime.sh")], capture_output=True, text=True)
        assert result.returncode == expected, result.stdout + result.stderr
        if expected:
            assert "runtime gate:" in result.stderr
            assert "owner mount gate OK" not in result.stdout


def test_candle_firewall_completes_without_feed_and_preserves_other_project(tmp_path):
    """Source only the functions; nft/Docker/DNS/state application never runs."""
    import os

    firewall = (ROOT / "scripts/enforce-ls-egress-firewall.sh").read_text()
    functions = tmp_path / "firewall-functions.sh"
    functions.write_text(firewall.split('if [ "$MODE" != "--bootstrap" ]')[0])
    mock_policy = tmp_path / "policy.json"
    mock_policy.write_text(json.dumps({"nftables": json.loads((ROOT / "tests/fixtures/ls-egress-backtest-policy.json").read_text())}))
    env = {**os.environ, "LS_EGRESS_FIREWALL_STATE_FILE": str(tmp_path / "state.json"), "POLICY_MOCK_FILE": str(mock_policy)}
    result = subprocess.run(["bash", "-c", '''
source "$1"
container_ip() { [ "$1" = ls-coordinator ] || return 99; printf '172.30.0.8'; }
nft_table_present() { return 1; }
resolve_container_identities_once
[ "$(array_csv TARGET_REST_SOURCES)" = 172.30.0.8 ]
[ "$(array_csv TARGET_WS_SOURCES)" = 172.30.0.8 ]
render_full_policy
nft_run() { cat "$POLICY_MOCK_FILE"; }
normalized_static_policy | sha256sum
''', "mock-firewall", str(functions)], env=env, capture_output=True, text=True)
    assert result.returncode == 0, result.stderr
    policy = result.stdout
    fingerprint = re.search(r'EXPECTED_POLICY_FINGERPRINT="([0-9a-f]{64})"', firewall).group(1)
    assert fingerprint in policy
    assert "mtd_ls_egress" not in policy
    assert 'iifname != "mtd-bt-ls" counter return' in policy
    assert "add chain inet mtd_backtest_ls_egress output" not in policy
    assert policy.index('iifname != "mtd-bt-ls"') < policy.index("tcp dport 8080")
    assert "add element inet mtd_backtest_ls_egress rest_sources { 172.30.0.8 }" in policy
    assert "add element inet mtd_backtest_ls_egress ws_sources { 172.30.0.8 }" in policy
    # Return ends only this base chain: WTS packets continue through WTS policy.
    fixture = json.loads((ROOT / "tests/fixtures/ls-egress-backtest-policy.json").read_text())
    rules = [item["rule"] for item in fixture if "rule" in item]
    assert rules[0]["expr"] == [
        {"match": {"op": "!=", "left": {"meta": {"key": "iifname"}}, "right": "mtd-bt-ls"}},
        {"return": None},
    ]
    # This mock checks text/JSON only; it does not evaluate nft rate limits.
    for port, role in ((8080, "REST"), (9443, "WS")):
        log_comment = f"MTD LS {role} deny log"
        reject_comment = f"MTD LS {role} deny new destination"
        assert (
            f'add rule inet mtd_backtest_ls_egress forward tcp dport {port} '
            f'limit rate 10/second burst 20 packets log prefix "MTD_LS_REJECT {role} " '
            f'comment "{log_comment}"\n'
            f'add rule inet mtd_backtest_ls_egress forward tcp dport {port} '
            f'counter reject comment "{reject_comment}"'
        ) in policy
        log_index = next(i for i, rule in enumerate(rules) if rule["comment"] == log_comment)
        port_match = {"match": {"op": "==", "left": {"payload": {"protocol": "tcp", "field": "dport"}}, "right": port}}
        assert rules[log_index]["expr"] == [
            port_match,
            {"limit": {"rate": 10, "per": "second", "burst": 20}},
            {"log": {"prefix": f"MTD_LS_REJECT {role} "}},
        ]
        assert rules[log_index + 1]["comment"] == reject_comment
        assert rules[log_index + 1]["expr"] == [
            port_match,
            {"reject": {"type": "icmpx", "expr": "port-unreachable"}},
        ]
