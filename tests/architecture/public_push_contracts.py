"""`scripts/check-public-push.sh` 비밀값 수집 계약(BT #86).

`.env` 의 모든 키를 기본 비밀로 보고(fail-closed) 비밀이 아닌 운영 설정 키만 허용목록으로
제외한다. 시험은 합성 값·합성 git 저장소만 쓰며 실제 `.env`·`data/secrets` 는 읽지 않는다.
"""

import os
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "check-public-push.sh"

NON_SECRET_IN_ENV_EXAMPLE = set(
    """
    API_GATEWAY_DATA_DIR API_GATEWAY_PORT API_GATEWAY_REQUIRED_CREDENTIAL_FILES APP_GID APP_UID BACKTESTER_DATA_DIR CANDLE_BONDS_DATA_DIR
    CANDLE_DERIVATIVES_DATA_DIR CANDLE_INDEX_CALENDAR_EVIDENCE_AT CANDLE_INDEX_DATA_DIR
    CANDLE_INGESTION_AUTO_PROMOTE CANDLE_INGESTION_RUN_REQUEST_CAP
    CANDLE_INGESTION_RUN_WALL_SECONDS CANDLE_INGESTION_SEED_ASSET CANDLE_INGESTION_SEED_ONCE
    CANDLE_INGESTION_SEED_SYMBOL CANDLE_MINUTE_PERIODS CANDLE_STORE_DATA_DIR CANDLE_UPDATE_AT
    CANDLE_UPDATE_AT_KRX CANDLE_UPDATE_AT_NXT CANDLE_UPDATE_ENABLED CANDLE_UPDATE_THROTTLE_MS
    CANDLE_UPDATE_VENUES CANDLE_UPDATE_WINDOW_DAYS_D CORE_ENGINE_DATA_DIR CORE_ENGINE_PORT
    DIAGNOSTICS_DATA_DIR DOCKER_GID IMAGE_TAG INVESTOR_FLOW_DATA_DIR KIS_API_TIMEOUT KIS_COLLECTION_RPS
    KIS_PROD_COLLECTION_PERCENT KIS_PRODUCT_CODE KIS_REIMPORT_DATA_DIR LEAN_BACKTEST_TIMEOUT_SECONDS
    LEAN_CONTAINER_CPUS LEAN_CONTAINER_MEMORY LEAN_CONTAINER_PIDS_LIMIT LEAN_ENGINE_IMAGE
    LEAN_IMAGE_PULL_TIMEOUT_SECONDS LEAN_MAX_CONCURRENT_RUNS LS_COORDINATOR_PORT
    LS_COORDINATOR_SECRETS_DIR LS_EGRESS_FIREWALL_STATE_REQUIRED LS_PROD_URL
    N1_RECONCILE_MAX_BYTES N1_RECONCILE_MAX_ENTRIES N1_RECONCILE_MAX_SERIES
    N1_RECONCILE_MAX_WALL_SECONDS NXT_ARCHIVER_DATA_DIR OPERATIONS_DATA_DIR RUST_LOG
    SEC_EGRESS_DIAGNOSTICS_HOST_DIR SEC_RECOVERY_FILE_GID SEC_REQUEST_MIN_INTERVAL_SECONDS
    SHARED_DATA_DIR TZ US_CANDLE_DEEPEN_AT_KST US_CANDLE_DEEPEN_ENABLED US_CANDLE_UPDATE_AT_ET
    US_CANDLE_UPDATE_ENABLED US_MINUTE_EVICTION_RISK_THRESHOLD US_MINUTE_OVERHEAD_FACTOR
    WEB_GATEWAY_BIND WEB_GATEWAY_PORT
    """.split()
)

SECRET_IN_ENV_EXAMPLE = {
    "FINNHUB_API_KEY",
    "KIS_PROD_APP_1", "KIS_PROD_APP_2", "KIS_PROD_APP_3",
    "KIS_PROD_SEC_1", "KIS_PROD_SEC_2", "KIS_PROD_SEC_3",
    "LS_PROD_APP_1", "LS_PROD_APP_2", "LS_PROD_APP_3",
    "LS_PROD_SEC_1", "LS_PROD_SEC_2", "LS_PROD_SEC_3",
    "NEXT_PUBLIC_WTS_URL", "NXT_ARCHIVE_CONTACT", "SEC_API_USER_AGENT",
}

# WTS 쪽 키 이름(교차 보호)과 미지 키: 모두 기본 비밀이어야 한다.
WTS_SECRET_KEYS = {"KIS_PROD_APP", "KIS_PROD_SEC", "LS_PROD_APP", "LS_PROD_SEC", "REDDIT_CLIENT_ID"}
UNKNOWN_KEYS = {"NEW_BROKER_CERT", "CUSTOM_WEBHOOK_TOKEN", "UNKNOWN_CREDENTIAL"}


def run(args, cwd=ROOT, env=None):
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        cwd=cwd,
        env={**os.environ, **(env or {})},
        capture_output=True,
        text=True,
    )


def test_env_example_classification_table_is_exact():
    result = run(["--classify-keys-from", ".env.example"])
    assert result.returncode == 0
    got = dict(line.split("=", 1) for line in result.stdout.split())
    expected = {k: "non-secret" for k in NON_SECRET_IN_ENV_EXAMPLE}
    expected.update({k: "secret" for k in SECRET_IN_ENV_EXAMPLE})
    assert got == expected
    assert (len(NON_SECRET_IN_ENV_EXAMPLE), len(SECRET_IN_ENV_EXAMPLE)) == (67, 16)
    for key, kind in expected.items():
        single = run(["--classify-key", key])
        assert (single.returncode, single.stdout.strip()) == (0, kind), key


def test_wts_keys_and_unknown_keys_fail_closed():
    for key in sorted(WTS_SECRET_KEYS | UNKNOWN_KEYS):
        assert run(["--classify-key", key]).stdout.strip() == "secret", key
    assert run(["--classify-key", "bad key"]).returncode == 2


def test_classify_works_outside_git(tmp_path):
    out = run(["--classify-key", "KIS_PROD_APP_1"], cwd=tmp_path)
    assert (out.returncode, out.stdout.strip()) == (0, "secret")


# --- 합성 git 저장소 E2E ---------------------------------------------------

LEAKS = {
    "KIS_PROD_APP_1": "FAKEkisAppTokenA1b2C3",
    "KIS_PROD_APP_2": "FAKEkisAppTokenB4d5E6",
    "KIS_PROD_APP_3": "FAKEkisAppTokenC7f8G9",
    "KIS_PROD_SEC_1": "Zq+(x)|y?{w}9fakeSecret",
    "KIS_PROD_SEC_2": "fakeKisSecretTwo+/abc1234",
    "KIS_PROD_SEC_3": "fakeKisSecretThree9876xy",
    "LS_PROD_APP_1": "FAKElsAppKeyOne112233",
    "LS_PROD_APP_2": "/fakeBase64Slash+AbC123==",
    "LS_PROD_APP_3": "FAKElsAppKeyThree445566",
    "LS_PROD_SEC_1": "fake-ls-secret-one-1122",
    "LS_PROD_SEC_2": "fake-ls-secret-two-3344",
    "LS_PROD_SEC_3": "fake-ls-secret-9876543210",
    "FINNHUB_API_KEY": "fakefinnhubkey12345",
    "SEC_API_USER_AGENT": "Fake Agent fake.person@fake-invalid.test",
    "NEXT_PUBLIC_WTS_URL": "https://private-host.fake-invalid.test/app",
}


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, text=True)


@pytest.fixture
def repo(tmp_path):
    r = tmp_path / "repo"
    r.mkdir()
    git(r, "init", "-q", "-b", "main")
    git(r, "config", "user.email", "t@fake-invalid.test")
    git(r, "config", "user.name", "t")
    (r / ".env.example").write_text(
        "SEC_API_USER_AGENT=Public Default Agent fake@fake-invalid.test\nRUST_LOG=\nTZ=Asia/Seoul\n"
        "NEW_BROKER_CERT=public+(default)|x?{y}\n"
    )
    git(r, "add", ".")
    git(r, "commit", "-qm", "base")
    lines = []
    for i, (k, v) in enumerate(LEAKS.items()):
        lines.append(f"   export {k}='{v}'\r\n" if i % 2 else f'{k}="{v}"\n')
    (tmp_path / "secrets.env").write_text(
        "# comment\n"
        + "".join(lines)
        + "RUST_LOG=debuglevelvalue\nTZ=Asia/Seoul\nLEAN_ENGINE_IMAGE=quantconnect/lean:fakelatest\n"
        + "LS_PROD_URL=https://openapi.fake-invalid.test:8080\n"
        + "NEW_BROKER_CERT=public+(default)|x?{y}\n"
    )
    return r


def check(repo):
    base = git(repo, "rev-list", "--max-parents=0", "HEAD").stdout.strip()
    return run([base, "HEAD"], cwd=repo, env={"PUBLIC_PUSH_SECRET_FILES": str(repo.parent / "secrets.env")})


@pytest.mark.parametrize("key", sorted(LEAKS))
def test_leak_in_diff_or_message_blocks_without_printing_value(repo, key):
    value = LEAKS[key]
    (repo / "doc.md").write_text(f"note {value} end\n")
    git(repo, "add", ".")
    git(repo, "commit", "-qm", "doc")
    out = check(repo)
    assert out.returncode == 1, out.stdout + out.stderr
    assert key in out.stdout
    assert value not in out.stdout + out.stderr

    git(repo, "reset", "-q", "--hard", "HEAD~1")
    git(repo, "commit", "-q", "--allow-empty", "-m", f"msg {value}")
    out = check(repo)
    assert out.returncode == 1, out.stdout + out.stderr
    assert value not in out.stdout + out.stderr


def test_non_secret_values_and_example_defaults_pass(repo):
    (repo / "ok.md").write_text(
        "RUST_LOG=debuglevelvalue\nTZ=Asia/Seoul\nLEAN_ENGINE_IMAGE=quantconnect/lean:fakelatest\n"
        "LS_PROD_URL=https://openapi.fake-invalid.test:8080\n"
        "SEC_API_USER_AGENT=Public Default Agent fake@fake-invalid.test\n"
        "NEW_BROKER_CERT=public+(default)|x?{y}\n"
    )
    git(repo, "add", ".")
    git(repo, "commit", "-qm", "ok")
    out = check(repo)
    assert out.returncode == 0, out.stdout + out.stderr
