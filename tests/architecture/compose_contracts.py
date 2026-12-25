# N1: core reads NXT evidence RO; the archiver reads the N2 contract RO.
# A second calendar writer or widening the CSV write mount was rejected.
# 결론: store writer는 exact RW mount만 받고, NXT 아카이버는 equity RO → roster
# 루트 RW → CSV 버킷 RO의 3층 경계로 메타데이터만 원자 교체한다. ls-market-feed는
# 명시적 비밀 아닌 설정과 coordinator HMAC secret만 받는다.
# 기각: candle-store 상위 전체 또는 NXT CSV 버킷을 RW로 여는 구성과 feed에 root
# `.env` 전체를 주입해 소유하지 않는 broker/account credential을 노출하는 구성.
from __future__ import annotations

import csv
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]


def _load_compose() -> dict:
    compose_path = ROOT / "docker-compose.yml"
    return yaml.safe_load(compose_path.read_text(encoding="utf-8"))


def test_every_compose_built_image_carries_the_source_revision_label():
    services = _load_compose()["services"]
    built = {name: service for name, service in services.items() if "build" in service}
    assert built

    checked_dockerfiles: set[Path] = set()
    for name, service in built.items():
        build = service["build"]
        assert (
            build.get("args", {}).get("VCS_REF") == "${IMAGE_REVISION:-unversioned}"
        ), name
        context = (ROOT / build["context"]).resolve()
        dockerfile = (context / build.get("dockerfile", "Dockerfile")).resolve()
        source = dockerfile.read_text(encoding="utf-8")
        assert 'ARG VCS_REF="unversioned"' in source, dockerfile
        assert 'LABEL org.opencontainers.image.revision="${VCS_REF}"' in source, (
            dockerfile
        )
        checked_dockerfiles.add(dockerfile)

    assert len(checked_dockerfiles) == 7


def test_source_build_allowlist_matches_compose_and_has_one_builder_per_image():
    compose = _load_compose()
    services = compose["services"]
    canonical_images = compose["x-source-images"]
    allowlist_path = ROOT / "scripts/source-build-images.tsv"
    with allowlist_path.open(encoding="utf-8", newline="") as handle:
        rows = list(csv.reader(handle, delimiter="\t"))

    assert all(len(row) == 3 for row in rows)
    allowlist = {service: (image_owner, role) for service, image_owner, role in rows}
    assert len(rows) == len(allowlist) == 7
    assert len(canonical_images) == 7
    built = {name: service for name, service in services.items() if "build" in service}
    assert set(allowlist) == set(built)
    for name, service in built.items():
        image_owner, role = allowlist[name]
        assert image_owner in canonical_images, name
        assert service["image"] == canonical_images[image_owner], name
        assert role in {"build", "shared"}, name
        assert services[image_owner]["image"] == service["image"], name
        assert allowlist[image_owner][1] == "build", name

    images = {service["image"] for service in built.values()}
    assert len(images) == 7
    for image in images:
        roles = [
            allowlist[name][1]
            for name, service in built.items()
            if service["image"] == image
        ]
        assert roles.count("build") == 1, image
    assert all("${IMAGE_" not in image or image.endswith(":${IMAGE_TAG:-latest}") for image in images)
    assert {service.get("pull_policy") for service in built.values()} == {"missing"}


def test_deploy_path_rejects_an_external_revision_before_compose_build():
    script = ROOT / "scripts/deploy-compose.sh"
    assert os.access(script, os.X_OK)
    source = script.read_text(encoding="utf-8")
    assert 'EXPECTED_REVISION="$(git rev-parse --verify HEAD)"' in source
    assert 'git cat-file -e "${EXPECTED_REVISION}^{commit}"' in source
    assert 'export IMAGE_REVISION="${EXPECTED_REVISION}"' in source
    assert "source-build-images.tsv" in source

    env = os.environ.copy()
    env["IMAGE_REVISION"] = "not-a-real-commit"
    result = subprocess.run(
        ["bash", str(script), "--check"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    assert result.returncode == 2
    assert "actual HEAD와 다릅니다" in result.stderr


def test_deploy_stages_coordinator_until_current_firewall_identity_is_ready():
    source = (ROOT / "scripts/deploy-compose.sh").read_text(encoding="utf-8")
    staged = "compose up -d --no-deps ls-coordinator core-engine"
    ready = "wait_for_coordinator_firewall_ready"
    full = 'compose up -d --wait --wait-timeout "${COMPOSE_WAIT_TIMEOUT:-3600}"'

    assert staged in source
    assert ready in source
    assert full in source
    deploy_case = source.index("  deploy)")
    assert deploy_case < source.index(staged, deploy_case)
    assert source.index(staged, deploy_case) < source.index(ready, deploy_case)
    assert source.index(ready, deploy_case) < source.index(full, deploy_case)
    materialize = "python3 scripts/materialize-owner-secret-files.py"
    fingerprints = "export API_GATEWAY_SECRET_FILES_FINGERPRINT LS_COORDINATOR_SECRET_FILES_FINGERPRINT"
    assert deploy_case < source.index(materialize) < source.index(fingerprints)
    assert source.index(fingerprints) < source.index(staged, deploy_case)
    assert "--changed-services" not in source
    assert "--force-recreate" not in source
    assert "--no-deps api-gateway" not in source
    services = _load_compose()["services"]
    for service, variable in (
        ("api-gateway", "API_GATEWAY_SECRET_FILES_FINGERPRINT"),
        ("ls-coordinator", "LS_COORDINATOR_SECRET_FILES_FINGERPRINT"),
    ):
        assert services[service]["labels"]["com.mytradingdesk.secret-files-fingerprint"] == "${" + variable + ":-unmaterialized}"
    for dependency in ("ls-coordinator", "core-engine", "lean-backtester"):
        assert services["api-gateway"]["depends_on"][dependency]["condition"] == "service_healthy"


def _deploy_fixture(tmp_path, *, fail_first=False, firewall_required=False):
    """Run the real deploy branch in a synthetic repository; never invoke Docker."""
    scripts = tmp_path / "scripts"
    scripts.mkdir()
    for name in ("deploy-compose.sh", "materialize-owner-secret-files.py",
                 "secret-files-fingerprint.py", "source-build-images.tsv"):
        shutil.copy2(ROOT / "scripts" / name, scripts / name)
    (tmp_path / ".env").write_text(
        "KIS_PROD_APP_1=synthetic-kis\nLS_PROD_APP_1=synthetic-ls\n")
    config = {"services": {
        name: {"image": service["image"], "build": {"args": {"VCS_REF": "fixture-revision"}},
               "volumes": [{"type": "bind", "target": spec.removesuffix(":ro").rsplit(":", 1)[1],
                            "read_only": spec.endswith(":ro")} for spec in service.get("volumes", [])]}
        for name, service in _load_compose()["services"].items() if "build" in service
    }}
    config["services"]["ls-coordinator"]["environment"] = {
        "LS_EGRESS_FIREWALL_STATE_REQUIRED": str(firewall_required).lower()}
    (tmp_path / "config.json").write_text(json.dumps(config))
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "git").write_text(
        '#!/bin/sh\ncase "$1" in rev-parse) echo "${FIXTURE_HEAD:-fixture-revision}";; '
        'cat-file) test "$3" != "${FIXTURE_UNKNOWN_COMMIT:-none}^{commit}";; *) exit 90;; esac\n')
    (bin_dir / "docker").write_text(f"#!{sys.executable}\n" + r'''
import json, os, sys
from pathlib import Path
args = sys.argv[1:]
verify = json.loads(Path("verify-runtime.json").read_text()) if Path("verify-runtime.json").exists() else {}
def mock_service(container):
    for name in json.loads(Path("config.json").read_text())["services"]:
        if verify.get(name, {}).get("container", name) == container:
            return name, verify.get(name, {})
    sys.exit(94)
def mock_volumes(service):
    return json.loads(Path("config.json").read_text())["services"][service]["volumes"]
if args[0] == "compose":
    if "config" in args:
        config = json.loads(Path("config.json").read_text())
        for service in config["services"].values():
            service["build"]["args"]["VCS_REF"] = os.environ["IMAGE_REVISION"]
        print(json.dumps(config))
    elif "up" in args:
        record = {"args": args, "fingerprints": [os.environ.get(name) for name in (
            "API_GATEWAY_SECRET_FILES_FINGERPRINT", "LS_COORDINATOR_SECRET_FILES_FINGERPRINT")]}
        with Path("calls.jsonl").open("a") as log:
            log.write(json.dumps(record) + "\n")
        if Path("fail-first").exists():
            Path("fail-first").unlink()
            sys.exit(42)
    elif "ps" in args:
        print(verify.get(args[-1], {}).get("container", args[-1]))
    elif "build" not in args:
        sys.exit(91)
elif args[:2] == ["image", "inspect"]:
    if verify:
        service = args[-1].split("mytradingdesk-backtest-", 1)[1].split(":", 1)[0]
        values = verify[service]
        print(values["local_id"] + " " + values["local_revision"]
              if "{{.Id}}" in args[3] else values["local_revision"])
    else:
        print("fixture-revision")
elif args[0] == "inspect" and "{{json .Mounts}}" in args[2]:
    service, spec = mock_service(args[-1])
    print(json.dumps([{"Type": "bind", "Destination": v["target"],
                       "RW": (not v["read_only"]) != (v["target"] in spec.get("flip_rw", []))}
                      for v in mock_volumes(service) if v["target"] not in spec.get("missing_mounts", [])]))
elif args[0] == "exec":
    service, spec = mock_service(args[1])
    if args[2:4] == ["cat", "/proc/1/mountinfo"]:
        for v in mock_volumes(service):
            if v["target"] not in spec.get("missing_mounts", []):
                print(f"1 2 0:1 / {v['target']} {'ro' if v['read_only'] else 'rw'},noatime - ext4 x rw")
    elif args[2] == "test":
        sys.exit(1 if args[-1] in spec.get("invisible_paths", []) else 0)
    elif args[2] == "wget":
        print(json.dumps({"calendar_reader": {"status": spec.get("calendar_status", "healthy")}}))
    else:
        sys.exit(93)
elif args[0] == "inspect" and verify:
    values = verify[args[-1]]
    print(values["state"] + " " + values["running_id"] + " " + values["running_revision"]
          if "{{.Image}}" in args[2] else values["state"]
          if ".State.Status" in args[2] else values["running_revision"])
elif args[0] == "inspect":
    if ".State.Health" in args[2]:
        Path("firewall-wait-called").touch()
    print("healthy" if ".State.Health" in args[2] else
          "running" if ".State.Status" in args[2] else "fixture-revision")
else:
    sys.exit(92)
''')
    for path in bin_dir.iterdir():
        path.chmod(0o755)
    if fail_first:
        (tmp_path / "fail-first").touch()
    env = {"PATH": str(bin_dir) + os.pathsep + os.defpath,
           "TMPDIR": str(tmp_path), "PYTHONDONTWRITEBYTECODE": "1"}
    return scripts, env


def _run_fixture_deploy(directory, env):
    return subprocess.run(["bash", "scripts/deploy-compose.sh"], cwd=directory,
                          env=env, text=True, capture_output=True, check=False)


def _fixture_fingerprints(directory):
    return [subprocess.check_output(
        [sys.executable, str(directory / "scripts/secret-files-fingerprint.py"),
         str(directory / "data/secrets" / owner)], text=True).strip()
        for owner in ("api-gateway", "ls-coordinator/credentials")]


def test_deploy_passes_calculated_fingerprints_to_compose(tmp_path):
    _, env = _deploy_fixture(tmp_path)
    result = _run_fixture_deploy(tmp_path, env)
    assert result.returncode == 0, result.stderr
    expected = _fixture_fingerprints(tmp_path)
    calls = [json.loads(line) for line in (tmp_path / "calls.jsonl").read_text().splitlines()]
    assert len(calls) == 2
    assert all(call["fingerprints"] == expected for call in calls)
    assert "--no-deps" in calls[0]["args"]
    assert "--wait" in calls[1]["args"]
    assert not (tmp_path / "firewall-wait-called").exists()


def test_deploy_waits_for_host_firewall_only_when_required(tmp_path):
    _, env = _deploy_fixture(tmp_path, firewall_required=True)
    result = _run_fixture_deploy(tmp_path, env)
    assert result.returncode == 0, result.stderr
    assert (tmp_path / "firewall-wait-called").exists()


def test_deploy_retries_with_same_fingerprints_after_partial_failure(tmp_path):
    _, env = _deploy_fixture(tmp_path, fail_first=True)
    first = _run_fixture_deploy(tmp_path, env)
    assert first.returncode == 42, first.stderr
    expected = _fixture_fingerprints(tmp_path)
    target = tmp_path / "data/secrets/api-gateway/kis-prod-app-1"
    before = target.stat()
    retry = _run_fixture_deploy(tmp_path, env)
    assert retry.returncode == 0, retry.stderr
    assert "api-gateway=0, ls-coordinator=0" in retry.stdout
    assert (target.stat().st_ino, target.stat().st_mtime_ns) == (before.st_ino, before.st_mtime_ns)
    calls = [json.loads(line) for line in (tmp_path / "calls.jsonl").read_text().splitlines()]
    assert len(calls) == 3
    assert all(call["fingerprints"] == expected for call in calls)
    assert "--wait" in calls[-1]["args"]


def test_verify_manifest_checks_approved_images_independently_of_head(tmp_path):
    _, env = _deploy_fixture(tmp_path)
    services = list(_load_compose()["x-source-images"])
    old, new, head = ("a" * 40, "b" * 40, "c" * 40)
    env.update(FIXTURE_HEAD=head, FIXTURE_UNKNOWN_COMMIT="0" * 40)
    approved = tmp_path / "approved.json"
    observed = tmp_path / "verify-runtime.json"

    def verify(*args, expected):
        result = subprocess.run(
            ["bash", "scripts/deploy-compose.sh", *args], cwd=tmp_path,
            env=env, text=True, capture_output=True, check=False,
        )
        assert result.returncode == expected, (args, result.stdout, result.stderr)
        return result.stdout

    def inventory(rebuilt):
        return {
            service: {"revision": new if index < rebuilt else old,
                      "image_id": f"sha256:{(index + (8 if index < rebuilt else 0)):064x}"}
            for index, service in enumerate(services)
        }

    def manifest(records, version=1):
        approved.write_text(json.dumps({"schema_version": version, "services": records}))

    def runtime(records):
        return {
            service: {"local_revision": item["revision"], "running_revision": item["revision"],
                      "local_id": item["image_id"], "running_id": item["image_id"],
                      "state": "running"}
            for service, item in records.items()
        }

    args = ("--verify", "--manifest", approved.name)
    for rebuilt in (0, 5):
        records = inventory(rebuilt)
        manifest(records)
        observed.write_text(json.dumps(runtime(records)))
        assert "services=7 images=7 containers=7" in verify(*args, expected=0)
        verify("--verify", expected=1)

    service = services[0]
    for key, value in (
        ("local_id", "sha256:" + "f" * 64), ("running_id", "sha256:" + "f" * 64),
        ("local_revision", head), ("running_revision", head), ("state", "exited"),
        ("container", ""), ("container", "one\ntwo"),
    ):
        actual = runtime(records)
        actual[service][key] = value
        observed.write_text(json.dumps(actual))
        verify(*args, expected=1)

    observed.write_text(json.dumps(runtime(records)))
    for invalid in (
        {key: value for key, value in records.items() if key != service},
        {**records, "unknown": records[service]},
        {**records, service: {}},
        {**records, service: {**records[service], "image_id": "sha256:invalid"}},
        {**records, service: {**records[service], "revision": "A" * 40}},
        {**records, service: {**records[service], "revision": "0" * 40}},
        [],
    ):
        manifest(invalid)
        verify(*args, expected=2)
    manifest(records, version=2)
    verify(*args, expected=2)
    approved.write_text("{")
    verify(*args, expected=2)
    approved.unlink()
    verify(*args, expected=2)
    verify("--verify", "--manifest", ".", expected=2)
    manifest(records)
    verify("--check", "--manifest", approved.name, expected=2)
    verify(*args, "--manifest", approved.name, expected=2)


# ---- B#21: every shipped source image keeps its build inputs in the Docker build context ----

def _ignore_regex(pattern: str) -> re.Pattern:
    """Docker (moby patternmatcher) pattern -> regex over a '/'-separated relative path."""
    out, i = "", 0
    while i < len(pattern):
        ch = pattern[i]
        if ch == "*":
            if pattern[i + 1:i + 2] == "*":
                while pattern[i + 1:i + 2] == "*":
                    i += 1
                if i + 1 == len(pattern):
                    out += ".*"
                elif pattern[i + 1] == "/":
                    out += "(.*/)?"
                    i += 1
                else:
                    out += ".*"
            else:
                out += "[^/]*"
        elif ch == "?":
            out += "[^/]"
        elif ch == "\\" and i + 1 < len(pattern):
            i += 1
            out += re.escape(pattern[i])
        elif ch == "[":
            end = pattern.find("]", i + 1)
            out += pattern[i:end + 1] if end > 0 else re.escape(ch)
            i = end if end > 0 else i
        else:
            out += re.escape(ch)
        i += 1
    return re.compile("^" + out + "$")


def _dockerignore_excludes(ignore_text: str, path: str) -> bool:
    patterns = []
    for line in ignore_text.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        negate = line.startswith("!")
        cleaned = os.path.normpath(line[1:] if negate else line).lstrip("/")
        patterns.append((negate, _ignore_regex(cleaned)))
    parts = path.split("/")
    candidates = ["/".join(parts[:n]) for n in range(1, len(parts) + 1)]
    excluded = False
    for negate, regex in patterns:
        if any(regex.match(candidate) for candidate in candidates):
            excluded = not negate
    return excluded


def _dockerfile_copy_sources(text: str):
    """Yield (sources, dest) of every COPY/ADD that reads from the build context."""
    for line in re.sub(r"\\\n", " ", text).splitlines():
        words = line.split()
        if len(words) < 3 or words[0].upper() not in ("COPY", "ADD"):
            continue
        flags = [w for w in words[1:] if w.startswith("--")]
        if any(f.startswith("--from=") for f in flags):
            continue
        args = [w for w in words[1:] if not w.startswith("--")]
        yield args[:-1], args[-1]


def _build_context(service: dict):
    build = service["build"]
    context = (ROOT / build["context"]).resolve()
    dockerfile = context / build["dockerfile"]
    sibling = dockerfile.with_name(dockerfile.name + ".dockerignore")
    ignore = sibling if sibling.exists() else context / ".dockerignore"
    return context, dockerfile, ignore.read_text(encoding="utf-8") if ignore.exists() else ""


def _tracked_under(context: Path, source: str) -> list[str]:
    """Git-tracked context-relative files a COPY source (file, directory or glob) selects."""
    listed = subprocess.check_output(
        ["git", "ls-files", "-z", "--", str(context)], cwd=ROOT).decode().split("\0")
    files = [(ROOT / p).resolve().relative_to(context).as_posix() for p in listed if p]
    clean = os.path.normpath(source)
    if clean == ".":
        return []  # whole-context copy: the ignore file is its intentional filter
    if any(c in clean for c in "*?["):
        return [f for f in files if _ignore_regex(clean).match(f)]
    return [f for f in files if f == clean or f.startswith(clean + "/")]


def _missing_build_inputs(service: dict, required: list[str] = ()) -> list[str]:
    """Context paths the Dockerfile copies (plus `required` extras) that the ignore file drops
    or the Dockerfile never copies. Empty list = the image can be built."""
    context, dockerfile, ignore = _build_context(service)
    missing = []
    copies = list(_dockerfile_copy_sources(dockerfile.read_text(encoding="utf-8")))
    for sources, _ in copies:
        for source in sources:
            files = _tracked_under(context, source)
            wildcard = any(c in source for c in "*?[")
            if not files and source != "." and not wildcard:
                missing.append(f"{source} (not in repository)")
            missing += [f for f in files if _dockerignore_excludes(ignore, f)]
    copied = {f for sources, _ in copies for src in sources for f in _tracked_under(context, src)}
    for path in required:
        if _dockerignore_excludes(ignore, path):
            missing.append(f"{path} (excluded by .dockerignore)")
        elif path not in copied and not any(src == "." for srcs, _ in copies for src in srcs):
            missing.append(f"{path} (not copied by Dockerfile)")
    return sorted(set(missing))


def _go_build_files(service: dict, context: Path) -> list[str]:
    module = (context / service["build"]["dockerfile"]).parent
    env = dict(os.environ, CGO_ENABLED="0", GOOS="linux", GOFLAGS="", GOWORK="off")
    fmt = '{{range .GoFiles}}{{$.Dir}}/{{.}}{{"\\n"}}{{end}}{{range .EmbedFiles}}{{$.Dir}}/{{.}}{{"\\n"}}{{end}}'
    listed = subprocess.check_output(
        ["go", "list", "-buildvcs=false", "-mod=readonly", "-deps", "-f", fmt, "."],
        cwd=module, env=env, text=True)
    files = {Path(p).resolve().relative_to(context).as_posix()
             for p in listed.splitlines() if Path(p).resolve().is_relative_to(context)}
    files |= {(module / name).relative_to(context).as_posix()
              for name in ("go.mod", "go.sum") if (module / name).exists()}
    return sorted(files)


def _rust_build_inputs(service: dict, context: Path) -> list[str]:
    """Cargo manifest/lock and the repository files production code pulls in with include_str!/include_bytes!."""
    crate = (context / service["build"]["dockerfile"]).parent
    inputs = {(crate / name).relative_to(context).as_posix() for name in ("Cargo.toml", "Cargo.lock")}
    for source in sorted((crate / "src").rglob("*.rs")):
        if re.search(r"(^|_)tests?\.rs$", source.name) or "tests" in source.relative_to(crate).parts[:-1]:
            continue
        text = source.read_text(encoding="utf-8")
        cut = text.find("#[cfg(test)]")
        for found in re.finditer(r'include_(?:str|bytes)!\(\s*"([^"]+)"', text if cut < 0 else text[:cut]):
            target = (source.parent / found.group(1)).resolve()
            if target.is_relative_to(context):
                inputs.add(target.relative_to(context).as_posix())
    return sorted(inputs)


def _source_services():
    rows = [line.split("\t")[0] for line in
            (ROOT / "scripts/source-build-images.tsv").read_text().splitlines() if line]
    return rows, _load_compose()["services"]


def _required_inputs(name: str, service: dict) -> list[str]:
    context, _, _ = _build_context(service)
    if name in ("api-gateway", "ls-coordinator"):
        return _go_build_files(service, context)
    if name == "core-engine":
        return _rust_build_inputs(service, context)
    return []


def test_source_image_build_contexts_contain_every_build_input():
    names, services = _source_services()
    assert len(names) == 7 and set(names) == {n for n, s in services.items() if "build" in s}
    problems = {name: found for name in names
                if (found := _missing_build_inputs(services[name], _required_inputs(name, services[name])))}
    assert not problems, f"build inputs missing from Docker build contexts: {problems}"


_IGNORED_PROBES = [".env", ".env.local", "secrets/a.key", "cert.pem", "node_modules/pkg/index.js",
                   "target/debug/bin", ".venv-tests/bin/python", "backtester/tests/fixtures/x.json"]


def test_dockerignores_exclude_secrets_and_debris_and_stale_copies_are_gone():
    root_ignore = (ROOT / ".dockerignore").read_text(encoding="utf-8")
    api_ignore = (ROOT / "apps/open-trading-api/.dockerignore").read_text(encoding="utf-8")
    for path in _IGNORED_PROBES[:-1]:
        assert _dockerignore_excludes(root_ignore, f"apps/web-gateway/{path}"), ("root", path)
    for path in _IGNORED_PROBES:
        assert _dockerignore_excludes(api_ignore, path), ("open-trading-api", path)
    assert not _dockerignore_excludes(api_ignore, "backtester/.env.example")
    assert not _dockerignore_excludes(root_ignore, "apps/web-gateway/nginx.conf")
    for stale in ("api-gateway-go", "backtester", "core-engine-rust"):
        assert not (ROOT / "apps/open-trading-api" / stale / ".dockerignore").exists(), stale


def test_every_dockerfile_base_image_is_digest_pinned_and_web_gateway_is_not_root():
    dockerfiles = [p for p in ROOT.joinpath("apps").rglob("Dockerfile")
                   if not {"node_modules", "target", ".next"} & set(p.parts)]
    dockerfiles.append(ROOT / "scripts/nxt-archiver.Dockerfile")
    assert len(dockerfiles) == 7, dockerfiles
    for dockerfile in dockerfiles:
        for line in dockerfile.read_text(encoding="utf-8").splitlines():
            if line.startswith("FROM "):
                assert re.search(r"@sha256:[0-9a-f]{64}", line), (dockerfile.name, line)
    gateway = (ROOT / "apps/web-gateway/Dockerfile").read_text(encoding="utf-8")
    assert re.search(r"^USER nginx$", gateway, re.M)


def test_build_context_gate_reports_excluded_inputs_and_missing_copy_sources(tmp_path, monkeypatch):
    # Mutation fixture: the ignore file drops one Go dependency file and one contract file, and
    # the Dockerfile copies a path that does not exist. The gate must name each of them.
    fake = tmp_path / "ctx"
    for relative in ("api-gateway-go/go.mod", "api-gateway-go/main.go", "api-gateway-go/skip.go",
                     "contracts/candle-slot-contract.json", "backtester/templates/a.yaml"):
        (fake / relative).parent.mkdir(parents=True, exist_ok=True)
        (fake / relative).write_text("x")
    service = {"build": {"context": str(fake), "dockerfile": "api-gateway-go/Dockerfile"}}
    (fake / "api-gateway-go/Dockerfile").write_text(
        "COPY api-gateway-go/ ./\nCOPY contracts/candle-slot-contract.json /app/\n"
        "COPY backtester/templates /t\nCOPY contracts/gone.json /app/\n")
    monkeypatch.setattr(sys.modules[__name__], "ROOT", fake)
    subprocess.check_call(["git", "init", "-q"], cwd=fake)
    subprocess.check_call(["git", "add", "-A", "-f"], cwd=fake)
    # Like the real file: a single-file contracts allow-list that forgets candle-slot-contract.json.
    (fake / ".dockerignore").write_text(
        "*\n!api-gateway-go/\n!api-gateway-go/**\napi-gateway-go/skip.go\n!contracts/other.json\n!backtester/templates/**\n")
    found = _missing_build_inputs(service, ["api-gateway-go/main.go", "api-gateway-go/skip.go", "api-gateway-go/extra.go"])
    assert "api-gateway-go/skip.go" in found, found
    assert "contracts/candle-slot-contract.json" in found, found
    assert "contracts/gone.json (not in repository)" in found, found
    assert "api-gateway-go/extra.go (not copied by Dockerfile)" in found, found
    assert not any(f.startswith(("api-gateway-go/main.go", "api-gateway-go/go.mod", "backtester")) for f in found), found


def test_verify_checks_real_container_mounts_and_calendar_visibility(tmp_path):
    # B#23: running/revision alone passed containers that lost a nested bind mount or
    # could not see the calendar data. --verify and --verify --manifest must both catch it.
    _, env = _deploy_fixture(tmp_path)
    services = list(_load_compose()["x-source-images"])
    head = "c" * 40
    env.update(FIXTURE_HEAD=head)
    records = {service: {"revision": head, "image_id": f"sha256:{index:064x}"}
               for index, service in enumerate(services)}
    (tmp_path / "approved.json").write_text(json.dumps({"schema_version": 1, "services": records}))

    def observe(**per_service):
        runtime = {service: {"local_revision": head, "running_revision": head,
                             "local_id": item["image_id"], "running_id": item["image_id"],
                             "state": "running", **per_service.get(service, {})}
                   for service, item in records.items()}
        (tmp_path / "verify-runtime.json").write_text(json.dumps(runtime))

    def verify(*extra):
        return subprocess.run(["bash", "scripts/deploy-compose.sh", "--verify", *extra],
                              cwd=tmp_path, env=env, text=True, capture_output=True, check=False)

    modes = ((), ("--manifest", "approved.json"))
    observe()
    for extra in modes:
        assert verify(*extra).returncode == 0, extra

    # (b) a nested bind mount missing from the running api-gateway
    observe(**{"api-gateway": {"missing_mounts": ["/app/data/shared"]}})
    for extra in modes:
        result = verify(*extra)
        assert result.returncode == 1 and "api-gateway: /app/data/shared" in result.stderr, (extra, result.stderr)
    # a declared RO mount that is actually RW is also a mismatch
    observe(**{"nxt-archiver": {"flip_rw": ["/app/data/candle-store/nxt/D"]}})
    for extra in modes:
        result = verify(*extra)
        assert result.returncode == 1 and "nxt-archiver: /app/data/candle-store/nxt/D" in result.stderr, (extra, result.stderr)

    # (c) calendar data invisible, or the service's own calendar reader not healthy
    observe(**{"core-engine": {"invisible_paths": ["/app/data/nxt-archiver"]}})
    for extra in modes:
        result = verify(*extra)
        assert result.returncode == 1 and "core-engine: /app/data/nxt-archiver" in result.stderr, (extra, result.stderr)
    observe(**{"api-gateway": {"calendar_status": "unavailable"}})
    for extra in modes:
        result = verify(*extra)
        assert result.returncode == 1 and "달력 reader" in result.stderr and "api-gateway" in result.stderr, (extra, result.stderr)


def test_shutdown_grace_covers_core_and_nxt():
    services = _load_compose()["services"]
    main = (ROOT / "apps/open-trading-api/core-engine-rust/src/main.rs").read_text()
    budgets = {
        phase: int(seconds) for phase, seconds in re.findall(
            r"const (HTTP_SHUTDOWN_WAIT|WRITER_DRAIN_WAIT|RUNTIME_SHUTDOWN_WAIT): Duration = Duration::from_secs\((\d+)\);",
            main,
        )
    }
    assert budgets == {
        "HTTP_SHUTDOWN_WAIT": 5, "WRITER_DRAIN_WAIT": 15, "RUNTIME_SHUTDOWN_WAIT": 5,
    }
    core_grace = services["core-engine"]["stop_grace_period"]
    assert core_grace == "30s"
    assert int(core_grace.removesuffix("s")) > sum(budgets.values())
    assert services["nxt-archiver"]["init"] is True
    assert services["nxt-archiver"]["stop_grace_period"] == "15s"


def test_manual_image_build_path_always_passes_the_actual_revision():
    source = (ROOT / "scripts/build-images.sh").read_text(encoding="utf-8")
    push_source = (ROOT / "scripts/push-images.sh").read_text(encoding="utf-8")
    deploy_source = (ROOT / "scripts/deploy-compose.sh").read_text(encoding="utf-8")
    assert "DEPLOY_ARGS=(--build-only)" in source
    assert "LIST_ARGS=(--list-images)" in push_source
    assert 'EXPECTED_REVISION="$(git rev-parse --verify HEAD)"' in deploy_source
    assert 'export IMAGE_REVISION="${EXPECTED_REVISION}"' in deploy_source
    assert "source-build-images.tsv" in deploy_source
    compose_source = (ROOT / "docker-compose.yml").read_text(encoding="utf-8")
    for legacy in ("IMAGE_NAMESPACE", "IMAGE_PULL_POLICY", "NO_CACHE"):
        assert f"${{{legacy}" not in compose_source
    assert compose_source.count("${IMAGE_TAG:-latest}") == 7
    for script_source in (source, push_source):
        assert "mytradingdesk-kis-api-gateway" not in script_source
        assert "mytradingdesk-tradingagents-web" not in script_source


def test_image_overrides_are_cli_only_and_preserve_candle_service_image_contract():
    script = ROOT / "scripts/deploy-compose.sh"
    result = subprocess.run(
        [
            "bash",
            str(script),
            "--check",
            "--namespace",
            "local/contract",
            "--tag",
            "test-tag",
        ],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    assert "services=7 images=7" in result.stdout

    env = os.environ.copy()
    env["IMAGE_TAG"] = "ambient-tag"
    rejected = subprocess.run(
        ["bash", str(script), "--check"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    assert rejected.returncode == 2
    assert "명시적 CLI 인자" in rejected.stderr


def test_dev_init_derives_bind_directories_and_delegates_secret_provisioning():
    script = ROOT / "scripts/init-dev-env.sh"
    source = script.read_text(encoding="utf-8")

    assert os.access(script, os.X_OK)
    assert "--profile '*'" in source
    assert "config --format json" in source
    assert 'volume.get("type") != "bind"' in source
    assert "source.relative_to(project_root)" in source
    assert '"${PROJECT_ROOT}/scripts/provision-runtime-secrets.sh"' in source
    assert '"${PROJECT_ROOT}/scripts/materialize-owner-secret-files.py"' in source
    assert "token_hex" not in source
    assert 'install -m 0640 "${PROJECT_ROOT}/.env.example"' in source
    assert '[[ ! -e "${PROJECT_ROOT}/.env" ]]' in source

    compose = _load_compose()
    local_bind_defaults: set[str] = set()
    for service in compose["services"].values():
        for volume in service.get("volumes", []):
            env_default = re.match(r"\$\{[^}:]+:-([^}]+)\}", volume)
            if env_default:
                local_bind_defaults.add(env_default.group(1))
            elif volume.startswith("./"):
                local_bind_defaults.add(volume.split(":", 1)[0])
    assert local_bind_defaults
    for bind_default in local_bind_defaults:
        assert bind_default not in source


def test_runtime_secret_provisioning_keeps_only_collection_auth_and_operator():
    source = (ROOT / "scripts/provision-runtime-secrets.sh").read_text()
    for principal in ("api-gateway", "core-engine", "ingestion"):
        assert f'provision "$LS_SECRET_ROOT/ls-coordinator-{principal}.key"' in source
    assert 'provision "$OPERATOR_SECRET"' in source
    for removed in ("market-feed.key", "repair-operator.key", "portfolio-account-hmac-key", "context-service"):
        assert removed not in source
    assert "secrets.token_hex(32)" in source
    assert "values not displayed" in source


def test_compose_keeps_quantconnect_lean_and_go_rust_boundaries():
    compose = _load_compose()
    services = compose["services"]

    assert "lean-backtester" in services
    assert "api-gateway" in services
    assert "core-engine" in services
    assert "context-service" not in services
    assert "tradingagents-web" not in services
    assert "workspace-ui" not in services
    assert "watch-bot-live-ui" not in services
    assert "strategy-builder-ui" not in services
    assert "trading-ui" not in services
    assert "watch-bot-dry-ui" not in services

    lean_env = services["lean-backtester"]["environment"]
    gateway_env = services["api-gateway"]["environment"]
    core_engine_env = services["core-engine"]["environment"]

    assert (
        lean_env["LEAN_ENGINE_IMAGE"]
        == "${LEAN_ENGINE_IMAGE:-quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4}"
    )
    assert lean_env["TRADING_API_GATEWAY_URL"] == "http://api-gateway:2997"
    assert "KIS_API_BASE_URL" not in lean_env
    assert gateway_env["RUST_ENGINE_URL"] == "http://core-engine:2998"
    assert gateway_env["LEAN_BACKTESTER_URL"] == "http://lean-backtester:8002"
    assert "CONTEXT_SERVICE_URL" not in gateway_env
    assert "TRADINGAGENTS_WEB_URL" not in gateway_env
    assert gateway_env["LS_COORDINATOR_URL"] == "http://ls-coordinator:2996"
    assert "REDIS_URL" not in gateway_env
    assert "PORTFOLIO_ACCOUNT_HMAC_KEY_FILE" not in gateway_env
    assert "env_file" not in services["api-gateway"]
    assert "env_file" not in services["lean-backtester"]
    assert gateway_env["API_GATEWAY_CREDENTIALS_DIR"] == "/run/secrets/api-gateway"
    # MK-4/U7: budgets are plain config; numbered credentials stay in owner files.
    assert gateway_env["KIS_COLLECTION_RPS"] == "${KIS_COLLECTION_RPS:-10}"
    assert gateway_env["KIS_PROD_COLLECTION_PERCENT"] == "${KIS_PROD_COLLECTION_PERCENT:-50}"
    assert "KIS_WS_APP_2" not in gateway_env and "KIS_WS_SEC_2" not in gateway_env
    forbidden_gateway_env = {
        "KIS_PROD_APP",
        "KIS_PROD_SEC",
        "KIS_HTS_ID",
        "KIS_PROD_ACCOUNT",
        "KIWOOM_PROD_APP_KEY",
        "KIWOOM_PROD_SECRET_KEY",
        "KIWOOM_PROD_ACCOUNT",
        "LS_PROD_ACCOUNT",
        "LS_PROD_ACCOUNT_PASSWORD",
        "TOSSINVEST_PROD_APP_KEY",
        "TOSSINVEST_PROD_SECRET_KEY",
    }
    assert forbidden_gateway_env.isdisjoint(gateway_env)
    context_credential_names = {
        "BOK_ECOS_API_KEY",
        "FINNHUB_API_KEY",
        "FRED_API_KEY",
        "KRX_OPENAPI_KEY",
        "OPENDART_API_KEY",
        "SEC_API_USER_AGENT",
    }
    assert core_engine_env["API_GATEWAY_INTERNAL_URL"] == "http://api-gateway:2997"
    assert "CONTEXT_SERVICE_URL" not in core_engine_env
    assert core_engine_env["LS_COORDINATOR_URL"] == "http://ls-coordinator:2996"
    # BT #1: SEC identity sync is core-only and shares the WTS egress protocol.
    assert core_engine_env["SEC_API_USER_AGENT"] == "${SEC_API_USER_AGENT:-}"
    assert (
        core_engine_env["SEC_EGRESS_DIAGNOSTICS_ROOT"]
        == "/app/data/sec-egress-diagnostics"
    )
    assert (
        core_engine_env["SEC_REQUEST_MIN_INTERVAL_SECONDS"]
        == "${SEC_REQUEST_MIN_INTERVAL_SECONDS:-1.1}"
    )
    assert core_engine_env["SEC_RECOVERY_FILE_GID"] == "${SEC_RECOVERY_FILE_GID:-1000}"
    assert "SEC_API_USER_AGENT" not in gateway_env
    assert "SEC_API_USER_AGENT" not in lean_env
    # D547: NXT archiver reads optional contact from env rather than hardcoding a personal email.
    assert services["nxt-archiver"]["environment"]["NXT_ARCHIVE_CONTACT"] == "${NXT_ARCHIVE_CONTACT:-}"
    # 단일 진입 계약: 웹 트래픽은 web-gateway(8080) 하위 경로만 쓴다. UI·피드·
    # 스크리너의 host publish는 폐기됐고, 게이트웨이/엔진/저장소는 호스트 진단
    # 전용 127.0.0.1 바인딩으로만 남는다(LAN 노출 금지).
    for retired in ["backtester-ui"]:
        assert "ports" not in services[retired], retired
    assert services["api-gateway"]["ports"] == ["127.0.0.1:${API_GATEWAY_PORT:-3097}:2997"]
    assert services["core-engine"]["ports"] == ["127.0.0.1:${CORE_ENGINE_PORT:-3098}:2998"]
    assert "redis" not in services
    assert services["web-gateway"]["ports"] == ["${WEB_GATEWAY_BIND:-127.0.0.1}:${WEB_GATEWAY_PORT:-8081}:8080"]
    web_deps = services["web-gateway"]["depends_on"]
    assert "workspace-ui" not in web_deps
    assert "watch-bot-live-ui" not in web_deps
    assert "strategy-builder-ui" not in web_deps
    assert "trading-ui" not in web_deps
    assert "watch-bot-dry-ui" not in web_deps

    gateway_deps = services["api-gateway"]["depends_on"]
    assert gateway_deps["core-engine"]["condition"] == "service_healthy"
    assert gateway_deps["lean-backtester"]["condition"] == "service_healthy"


def test_track_d_volume_cutover_uses_app_roots_and_exact_domain_mounts():
    compose = _load_compose()
    services = compose["services"]

    expected = {
        "lean-backtester": {
            "${BACKTESTER_DATA_DIR:-./data/backtester}:/app/data",
            "${CORE_ENGINE_DATA_DIR:-./data/core-engine}/candle-ingestion/row-proofs:/app/data/candle-ingestion/row-proofs:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}:/app/data/candle-store:ro",
            "${CANDLE_INDEX_DATA_DIR:-./data/candle-store/index}:/app/data/candle-store/index:ro",
            "${SHARED_DATA_DIR:-./data/shared}:/app/data/shared:ro",
            "/var/run/docker.sock:/var/run/docker.sock",
        },
        "ls-coordinator": {
            "${OPERATIONS_DATA_DIR:-./data/operations}:/app/data",
            "./data/secrets/ls-coordinator/credentials:/run/credentials/ls-coordinator:ro",
        },
        "api-gateway": {
            "${API_GATEWAY_DATA_DIR:-./data/api-gateway}:/app/data",
            "${NXT_ARCHIVER_DATA_DIR:-./data/nxt-archiver}:/app/data/nxt-archiver:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}:/app/data/candle-store:ro",
            "${CANDLE_INDEX_DATA_DIR:-./data/candle-store/index}:/app/data/candle-store/index:ro",
            "${INVESTOR_FLOW_DATA_DIR:-./data/candle-store/investor-flow}:/app/data/investor-flow-store:ro",
            "${SHARED_DATA_DIR:-./data/shared}:/app/data/shared",
            "${DIAGNOSTICS_DATA_DIR:-./data/diagnostics}:/app/data/diagnostics",
            "${BACKTESTER_DATA_DIR:-./data/backtester}:/app/data/backtester",
            "./data/secrets/api-gateway:/run/secrets/api-gateway:ro",
        },
        "core-engine": {
            "${CORE_ENGINE_DATA_DIR:-./data/core-engine}:/app/data",
            # F3 run artifacts must survive container recreation outside canonical root.
            "${KIS_REIMPORT_DATA_DIR:-./data/kis-reimport}:/app/data-kis-reimport",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}:/app/data/candle-store",
            "${CANDLE_INDEX_DATA_DIR:-./data/candle-store/index}:/app/data/candle-store/index",
            "${CANDLE_DERIVATIVES_DATA_DIR:-./data/candle-store/derivatives}:/app/data/candle-store/derivatives",
            "${CANDLE_BONDS_DATA_DIR:-./data/candle-store/bonds}:/app/data/candle-store/bonds",
            "${INVESTOR_FLOW_DATA_DIR:-./data/candle-store/investor-flow}:/app/data/investor-flow-store",
            "${SHARED_DATA_DIR:-./data/shared}:/app/data/shared",
            "${BACKTESTER_DATA_DIR:-./data/backtester}:/app/data/backtester",
            "${OPERATIONS_DATA_DIR:-./data/operations}:/app/data/operations:ro",
            "${NXT_ARCHIVER_DATA_DIR:-./data/nxt-archiver}:/app/data/nxt-archiver:ro",
            "${SEC_EGRESS_DIAGNOSTICS_HOST_DIR:-./data/diagnostics/sec-egress}:/app/data/sec-egress-diagnostics",
        },
        "nxt-archiver": {
            "${NXT_ARCHIVER_DATA_DIR:-./data/nxt-archiver}:/app/data",
            # N1 live rule projection reads the exact historical cutover; no write grant.
            "${SHARED_DATA_DIR:-./data/shared}:/app/data/shared:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}:/app/data/candle-store:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt:/app/data/candle-store/nxt",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt/1m:/app/data/candle-store/nxt/1m:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt/D:/app/data/candle-store/nxt/D:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt/W:/app/data/candle-store/nxt/W:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt/M:/app/data/candle-store/nxt/M:ro",
            "${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt/Y:/app/data/candle-store/nxt/Y:ro",
            "${DIAGNOSTICS_DATA_DIR:-./data/diagnostics}/nxt-archiver:/app/data/diagnostics/nxt-archiver",
        },
    }
    for service, mounts in expected.items():
        assert set(services[service].get("volumes", [])) == mounts, service

    for service in services.values():
        assert all(
            "data/open-trading-api" not in mount for mount in service.get("volumes", [])
        )


    lean_env = services["lean-backtester"]["environment"]
    assert lean_env["BACKTEST_TEMPLATE_DIR"] == "/app/data/templates"
    assert lean_env["KIS_MCP_DATA_DIR"] == "/app/data/mcp"
    assert lean_env["KIS_TOKEN_DIR"] == "/app/data/kis-tokens"

    assert "KIS_HTS_ID" not in services["api-gateway"]["environment"]




def test_nxt_archiver_mount_smoke_is_isolated_and_exercises_rw_ro_boundaries():
    overlay = yaml.safe_load(
        (ROOT / "tests/compose/nxt-archiver-mount-smoke.yml").read_text(
            encoding="utf-8"
        )
    )
    assert overlay == {"services": {"nxt-archiver": {"network_mode": "none"}}}

    source = (ROOT / "scripts/verify-nxt-archiver-mounts.sh").read_text(
        encoding="utf-8"
    )
    assert "mktemp -d /tmp/mtd-nxt-archiver-mounts.XXXXXX" in source
    assert 'CANDLE_STORE_DATA_DIR="${smoke_root}/equity"' in source
    assert 'NXT_ARCHIVER_DATA_DIR="${smoke_root}/archiver"' in source
    assert 'DIAGNOSTICS_DATA_DIR="${smoke_root}/diagnostics"' in source
    assert '"${REPO_ROOT}/docker-compose.yml"' in source
    assert '"${REPO_ROOT}/tests/compose/nxt-archiver-mount-smoke.yml"' in source
    assert "--no-deps" in source
    assert "--entrypoint /bin/sh" in source
    assert 'mv "${temporary}" "${roster}"' in source
    assert "/app/data/candle-store/.must-stay-read-only" in source
    assert "for bucket in 1m D W M Y" in source
    assert "/app/data/candle-store/nxt/${bucket}/.must-stay-read-only" in source


def test_track_d_entrypoints_and_defaults_stay_inside_exact_mounts():
    lean_store = (
        ROOT / "apps/open-trading-api/backtester/lean_backend/historical_store.py"
    ).read_text(encoding="utf-8")
    benchmark_store = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/benchmark_store.rs"
    ).read_text(encoding="utf-8")
    report = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/backtester/report.rs"
    ).read_text(encoding="utf-8")
    assert 'self.root = data_root / "candle-store"' in lean_store
    assert 'path = path / "index"' in lean_store
    assert '.join("candle-store/index")' in benchmark_store
    assert 'benchmark_store::csv_path(data_root, benchmark.store_market(), &timeframe, benchmark.id)' in report
    assert 'benchmark_store::read(cache, data_root, benchmark.store_market(), &timeframe, benchmark.id)' in report
    assert 'join("data/index/' not in report

    strategies = (
        ROOT / "apps/open-trading-api/api-gateway-go/handlers/strategies.go"
    ).read_text(encoding="utf-8")
    assert 'return "/app/data/shared/strategies"' in strategies
    assert 'dirs = append(dirs, "/app/data/backtester/templates")' in strategies


def test_candle_routes_have_no_removed_wts_upstream():
    nginx = (ROOT / "apps/web-gateway/nginx.conf").read_text()
    entry = (ROOT / "apps/web-gateway/html/index.html").read_text()
    assert "location /backtest" in nginx
    assert "http://backtester-ui:3000" in nginx
    assert "/backtest" in entry
    for removed in ("workspace-ui", "watch-bot-live-ui", "context-service", "/trading", "/builder", "/watch-dry", "/watch-live", "/agents", "/core/"):
        assert removed not in nginx
    assert 'try_files $uri =404;' in nginx


_ENTRY_PAGE_HARNESS = r"""
const script = require("fs").readFileSync(0, "utf8");
const stored = new Map(process.argv[1] ? [[process.argv[2], process.argv[1]]] : []);
const writes = [];
const attrs = { "data-theme": "light" };
const root = { getAttribute: name => attrs[name], setAttribute: (name, value) => { attrs[name] = value; } };
const docAttrs = {};
const docStyle = {};
const documentElement = {
  getAttribute: name => docAttrs[name],
  setAttribute: (name, value) => { docAttrs[name] = value; },
  style: docStyle,
};
const cards = [];
let click = null;
const button = { textContent: "", addEventListener: (type, handler) => { if (type === "click") click = handler; } };
const document = {
  documentElement,
  querySelector: selector => (selector === ".ds-root" ? root : null),
  getElementById: id => (id === "themeToggle" ? button : id === "grid" ? { appendChild: card => cards.push(card) } : null),
  createElement: () => ({}),
};
const localStorage = {
  getItem: key => (stored.has(key) ? stored.get(key) : null),
  setItem: (key, value) => { writes.push([key, value]); stored.set(key, value); },
};
new Function("document", "localStorage", script)(document, localStorage);
const initial = attrs["data-theme"];
const initialDocTheme = docAttrs["data-theme"];
const initialColorScheme = docStyle.colorScheme;
click();
process.stdout.write(JSON.stringify({
  initial,
  after: attrs["data-theme"],
  initialDocTheme,
  initialColorScheme,
  afterDocTheme: docAttrs["data-theme"],
  afterColorScheme: docStyle.colorScheme,
  writes,
  cards: cards.map(card => card.innerHTML),
}));
"""


def _run_entry_page_script(script: str, stored_theme: str, key: str) -> dict:
    node = shutil.which("node")
    assert node, "node is required to execute the entry page script"
    result = subprocess.run(
        [node, "-e", _ENTRY_PAGE_HARNESS, stored_theme, key],
        input=script,
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(result.stdout)


def test_entry_page_shares_backtester_theme_and_uses_user_wording():
    # LIVE3 N04/N05/08/09: run the entry page's own script. The theme it reads
    # and the theme its toggle writes must use the key the backtester's shared
    # hook reads; small text stays off the faint token (below 4.5:1); the text
    # a visitor sees names no engine, API, internal term or raw path.
    entry = (ROOT / "apps/web-gateway/html/index.html").read_text(encoding="utf-8")
    hook = (
        ROOT / "apps/open-trading-api/frontend-shared/src/hooks/use-ds-theme.tsx"
    ).read_text(encoding="utf-8")
    key = re.search(r'DS_THEME_STORAGE_KEY = "([^"]+)"', hook).group(1)
    script = re.search(r"<script>(.*?)</script>", entry, re.S).group(1)

    chosen = _run_entry_page_script(script, "", key)
    assert chosen["initial"] == "light"
    assert chosen["initialDocTheme"] == "light"
    assert chosen["initialColorScheme"] == "light"
    assert chosen["after"] == "dark"
    assert chosen["afterDocTheme"] == "dark"
    assert chosen["afterColorScheme"] == "dark"
    assert chosen["writes"] == [[key, "dark"]]
    restored = _run_entry_page_script(script, "dark", key)
    assert restored["initial"] == "dark"
    assert restored["initialDocTheme"] == "dark"
    assert restored["initialColorScheme"] == "dark"

    style = re.search(r"<style>(.*?)</style>", entry, re.S).group(1)
    assert "--ds-ink-faint" not in style
    gateway_landing_css = (
        ROOT / "apps/open-trading-api/frontend-shared/src/design/gateway-landing.css"
    ).read_text(encoding="utf-8")
    assert "--ds-ink-faint" not in gateway_landing_css
    markup = re.sub(r"<!--.*?-->|<script>.*?</script>|<style>.*?</style>", " ", entry, flags=re.S)
    visible = re.sub(r"<[^>]+>", " ", markup + " ".join(chosen["cards"]))
    for internal in ("LEAN", "API", "좌표", "등재", "적재", "/backtest"):
        assert internal not in visible, internal


def test_web_gateway_compresses_large_payloads_without_gzipping_sse():
    nginx = (ROOT / "apps/web-gateway/nginx.conf").read_text(encoding="utf-8")

    for directive in (
        "gzip on;",
        "gzip_vary on;",
        "gzip_proxied any;",
        "gzip_comp_level 5;",
        "gzip_min_length 1024;",
        "application/json",
    ):
        assert directive in nginx
    gzip_types = nginx.split("gzip_types", 1)[1].split(";", 1)[0]
    assert "text/event-stream" not in gzip_types


def test_numbered_collection_keys_have_exact_owner_mounts():
    services = _load_compose()["services"]
    assert "./data/secrets/api-gateway:/run/secrets/api-gateway:ro" in services["api-gateway"]["volumes"]
    assert services["api-gateway"]["environment"]["API_GATEWAY_CREDENTIALS_DIR"] == "/run/secrets/api-gateway"
    assert "./data/secrets/ls-coordinator/credentials:/run/credentials/ls-coordinator:ro" in services["ls-coordinator"]["volumes"]
    assert services["ls-coordinator"]["environment"]["LS_COORDINATOR_CREDENTIALS_DIR"] == "/run/credentials/ls-coordinator"
    for service in services.values():
        assert "env_file" not in service
        assert not any(re.match(r"(?:KIS|LS)_(?:PROD|WS)_(?:APP|SEC)", key) for key in service.get("environment", {}))


def test_compose_candle_project_names_and_startup_graph_are_isolated():
    compose = _load_compose()
    assert compose["name"] == "mtd-backtest"
    services = compose["services"]
    assert all(image.startswith("fentanest/mytradingdesk-backtest-") for image in compose["x-source-images"].values())
    assert all("container_name" not in service for service in services.values())
    assert compose["networks"] == {"default": {"driver_opts": {"com.docker.network.bridge.name": "mtd-bt-ls"}}}
    assert "volumes" not in compose
    assert not services["nxt-archiver"].get("depends_on")
    assert "api-gateway" not in services["core-engine"]["depends_on"]
    assert services["core-engine"]["depends_on"]["ls-coordinator"]["condition"] == "service_started"
    for name in ("backtester-ui", "web-gateway"):
        assert services[name]["depends_on"]["api-gateway"]["condition"] == "service_started"
    def visit(name, stack):
        assert name not in stack, stack + [name]
        for dependency in services[name].get("depends_on", {}):
            assert dependency in services
            visit(dependency, stack + [name])
    for name in services:
        visit(name, [])


def _bind_mount(volume: object):
    """Parse one compose bind string into (source, container_target, mode)."""
    text = str(volume)
    mode = "rw"
    if text.endswith(":ro"):
        text = text[:-3]
        mode = "ro"
    elif text.endswith(":rw"):
        text = text[:-3]
    # The source may itself contain ':' inside ${VAR:-default}; the separator is
    # the last ':' immediately followed by the absolute container target.
    split = text.rfind(":/")
    if split < 0:
        return None
    source, target = text[:split], text[split + 1:]
    if not target.startswith("/"):
        return None
    if not (source.startswith(".") or source.startswith("/") or source.startswith("$")):
        return None
    return source, target, mode


def _source_default(source: str) -> str:
    match = re.fullmatch(r"\$\{[^}:]+:-(.*)\}", source)
    return match.group(1) if match else source


def _default_under(child: str, parent: str) -> bool:
    parent = parent.rstrip("/")
    return child == parent or child.startswith(parent + "/")


def _source_inside(child: str, parent: str) -> bool:
    return (
        child == parent
        or child.startswith(parent.rstrip("/") + "/")
        or _default_under(_source_default(child), _source_default(parent))
    )


def _depends_chain(services: dict, name: str) -> set[str]:
    seen: set[str] = set()
    pending = [name]
    while pending:
        current = pending.pop()
        deps = services[current].get("depends_on") or {}
        names = deps if isinstance(deps, dict) else {dep: None for dep in deps}
        for dependency in names:
            if dependency not in seen:
                seen.add(dependency)
                pending.append(dependency)
    return seen


def test_nested_ro_sibling_mounts_wait_for_rw_parent_provisioner():
    services = _load_compose()["services"]
    lean_deps = services["lean-backtester"]["depends_on"]
    assert lean_deps["core-engine"]["condition"] == "service_started"

    for name, service in services.items():
        mounts = [parsed for parsed in map(_bind_mount, service.get("volumes") or []) if parsed]
        ancestors = _depends_chain(services, name)
        for parent_source, parent_target, parent_mode in mounts:
            if parent_mode != "ro":
                continue
            prefix = parent_target.rstrip("/") + "/"
            external_nested = [
                (nested_target, nested_source)
                for nested_source, nested_target, _mode in mounts
                if nested_target.startswith(prefix)
                and not _source_inside(nested_source, parent_source)
            ]
            if not external_nested:
                continue
            providers = []
            for candidate, other in services.items():
                if candidate == name:
                    continue
                candidate_mounts = [
                    parsed for parsed in map(_bind_mount, other.get("volumes") or []) if parsed
                ]
                parent_rw = any(
                    source == parent_source and target == parent_target and mode == "rw"
                    for source, target, mode in candidate_mounts
                )
                nested_rw = all(
                    any(target == nested_target and mode == "rw" for _src, target, mode in candidate_mounts)
                    for nested_target, _nested_source in external_nested
                )
                if parent_rw and nested_rw:
                    providers.append(candidate)
            assert providers, f"{name}: no service provisions the RW parent {parent_target}"
            assert set(providers) & ancestors, (
                f"{name}: nested :ro sibling mounts require a RW parent provisioner "
                f"({providers}) to start first, but depends_on has {sorted(ancestors)}"
            )


# ---- BT #97-b: non-root containers and the data-ownership migration script ----
NONROOT_COMPOSE_USER = "${APP_UID:-1000}:${APP_GID:-1000}"
NONROOT_SERVICES = ("ls-coordinator", "api-gateway", "core-engine", "nxt-archiver", "lean-backtester")
MIGRATE_SCRIPT = ROOT / "scripts" / "migrate-data-ownership.sh"


def _final_stage_user_lines(dockerfile: Path) -> list[str]:
    stages = re.split(r"(?im)^FROM\b", dockerfile.read_text(encoding="utf-8"))
    return re.findall(r"(?im)^USER\s+(\S+)", stages[-1])


def test_every_built_service_runs_its_final_stage_as_non_root():
    services = _load_compose()["services"]
    built = {n: s for n, s in services.items() if "build" in s}
    assert len(built) == 7
    for name, service in built.items():
        build = service["build"]
        dockerfile = (ROOT / build["context"] / build.get("dockerfile", "Dockerfile")).resolve()
        users = _final_stage_user_lines(dockerfile)
        assert users, f"{name}: final stage has no USER"
        assert users[-1].split(":")[0] not in {"root", "0"}, f"{name}: runs as root"


def test_compose_runs_five_services_as_app_user_and_lean_joins_docker_group():
    services = _load_compose()["services"]
    for name in NONROOT_SERVICES:
        assert services[name].get("user") == NONROOT_COMPOSE_USER, name
    assert services["lean-backtester"].get("group_add") == ["${DOCKER_GID:-984}"]


def _migration_env(tmp_path: Path, log: Path) -> dict:
    fake = tmp_path / "fakechown"
    fake.write_text(f'#!/bin/sh\necho "$@" >> "{log}"\n', encoding="utf-8")
    fake.chmod(0o755)
    return {**os.environ, "MIGRATE_CHOWN": str(fake)}


def _migration_tree(tmp_path: Path) -> Path:
    root = tmp_path / "repo"
    (root / "data/operations").mkdir(parents=True)
    (root / "data/secrets/owner").mkdir(parents=True)
    (root / "data/api-gateway").mkdir()
    (root / "data/api-gateway/file").write_text("x", encoding="utf-8")
    (root / "data/secrets/owner/key").write_text("not-a-secret", encoding="utf-8")
    (root / "data/api-gateway/link").symlink_to("/etc")
    (root / "data/secrets").chmod(0o700)
    (root / "data/secrets/owner/key").chmod(0o600)
    return root


def _migrate(tmp_path: Path, root: Path, *args: str, log: Path) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["bash", str(MIGRATE_SCRIPT), "--root", str(root), *args],
        env=_migration_env(tmp_path, log), capture_output=True, text=True,
    )


def test_migrate_dry_run_changes_nothing_and_writes_no_manifest(tmp_path):
    root, log = _migration_tree(tmp_path), tmp_path / "chown.log"
    manifest = tmp_path / "m.manifest"
    result = _migrate(tmp_path, root, "--dry-run", "--uid", "4242", "--gid", "4242",
                      "--manifest", str(manifest), log=log)
    assert result.returncode == 0, result.stderr
    assert "would change" in result.stdout
    assert not log.exists() and not manifest.exists()


def test_migrate_is_idempotent_follows_no_symlink_and_keeps_modes(tmp_path):
    root, log = _migration_tree(tmp_path), tmp_path / "chown.log"
    manifest = tmp_path / "m.manifest"
    uid, gid = str(os.getuid()), str(os.getgid())
    # Already owned by the target: zero changes, zero chown calls.
    same = _migrate(tmp_path, root, "--uid", uid, "--gid", gid, "--manifest", str(manifest), log=log)
    assert same.returncode == 0 and "changed 0 of" in same.stdout, same.stdout
    assert not log.exists()
    # Different target: every entry changes, the symlink itself via -h, never its target.
    moved = _migrate(tmp_path, root, "--uid", "4242", "--gid", "4242", "--manifest", str(manifest), log=log)
    assert moved.returncode == 0, moved.stderr
    calls = log.read_text(encoding="utf-8").splitlines()
    assert all(c.startswith("-h -- 4242:4242 ") for c in calls)
    assert not any(c.endswith(" /etc") for c in calls)
    rows = manifest.read_text(encoding="utf-8").splitlines()
    assert rows[0].startswith(f"{uid} {gid} ")
    batched = [path for c in calls for path in c.removeprefix("-h -- 4242:4242 ").split(" ")]
    assert sorted(batched) == sorted(r.split(" ", 2)[2] for r in rows)
    assert oct((root / "data/secrets").stat().st_mode & 0o777) == "0o700"
    assert oct((root / "data/secrets/owner/key").stat().st_mode & 0o777) == "0o600"


def test_migrate_unreadable_directory_fails_closed(tmp_path):
    root, log = _migration_tree(tmp_path), tmp_path / "chown.log"
    locked = root / "data/api-gateway/locked"
    locked.mkdir()
    (locked / "inner").write_text("x", encoding="utf-8")
    locked.chmod(0o000)
    try:
        result = _migrate(tmp_path, root, "--dry-run", "--uid", "4242", "--gid", "4242", log=log)
    finally:
        locked.chmod(0o700)
    assert result.returncode == 1, result.stdout + result.stderr
    assert "find failed" in result.stderr and "errors 0" not in result.stdout


def test_migrate_batches_chown_and_rollback(tmp_path):
    root, log = _migration_tree(tmp_path), tmp_path / "chown.log"
    manifest = tmp_path / "m.manifest"
    env = {"MIGRATE_BATCH_SIZE": "2"}
    migrate = subprocess.run(
        ["bash", str(MIGRATE_SCRIPT), "--root", str(root), "--uid", "4242", "--gid", "4242",
         "--manifest", str(manifest)],
        env={**_migration_env(tmp_path, log), **env}, capture_output=True, text=True,
    )
    assert migrate.returncode == 0, migrate.stderr
    rows = manifest.read_text(encoding="utf-8").splitlines()
    calls = log.read_text(encoding="utf-8").splitlines()
    assert len(calls) < len(rows)
    batched = [p for c in calls for p in c.removeprefix("-h -- 4242:4242 ").split(" ")]
    assert sorted(batched) == sorted(r.split(" ", 2)[2] for r in rows)
    # The fake chown changed nothing; hand-write rows whose recorded owner differs from the current one.
    log.unlink()
    files = [root / f"data/api-gateway/rb{i}" for i in range(5)]
    for f in files:
        f.write_text("x", encoding="utf-8")
    rb = tmp_path / "rb.manifest"
    rb.write_text("".join(f"4242 4242 {f}\n" for f in files), encoding="utf-8")
    back = subprocess.run(
        ["bash", str(MIGRATE_SCRIPT), "--root", str(root), "--rollback", str(rb)],
        env={**_migration_env(tmp_path, log), **env}, capture_output=True, text=True,
    )
    assert back.returncode == 0, back.stderr
    rcalls = log.read_text(encoding="utf-8").splitlines()
    assert len(rcalls) == 3 and all(c.startswith("-h -- 4242:4242 ") for c in rcalls)
    restored = [p for c in rcalls for p in c.removeprefix("-h -- 4242:4242 ").split(" ")]
    assert sorted(restored) == sorted(str(f) for f in files)


def test_migrate_rejects_bad_ids_and_escaping_rollback_manifests(tmp_path):
    root, log = _migration_tree(tmp_path), tmp_path / "chown.log"
    assert _migrate(tmp_path, root, "--uid", "abc", log=log).returncode == 2
    assert _migrate(tmp_path, root, "--gid", "-1", log=log).returncode == 2
    good = tmp_path / "good.manifest"
    good.write_text(f"0 0 {root}/data/api-gateway/file\n", encoding="utf-8")
    ok = _migrate(tmp_path, root, "--rollback", str(good), "--dry-run", log=log)
    assert ok.returncode == 0 and "would restore" in ok.stdout, ok.stdout
    for bad_path in (f"{root}/data/../../etc/passwd", "/etc/passwd"):
        bad = tmp_path / "bad.manifest"
        bad.write_text(f"0 0 {bad_path}\n", encoding="utf-8")
        assert _migrate(tmp_path, root, "--rollback", str(bad), "--dry-run", log=log).returncode == 2
    assert not log.exists()


def test_runbook_documents_ownership_migration_and_docker_sock_root_equivalence():
    runbook = (ROOT / "docs/deployment-runbook.md").read_text(encoding="utf-8")
    section = runbook.split("## 비-루트 컨테이너 전환 및 데이터 소유권 이관 (BT #97-b)", 1)[1]
    assert "migrate-data-ownership.sh" in section and "--rollback" in section and "--dry-run" in section
    assert "docker.sock" in section and "사실상 호스트 root와 동등" in section
