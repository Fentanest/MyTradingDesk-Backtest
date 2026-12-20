"""Lean Docker 실행기

Docker 컨테이너로 Lean 백테스트 직접 실행. (Lean CLI 불필요)
"""

import json
import logging
import os
import re
import subprocess
from dataclasses import dataclass, field
from datetime import datetime
from functools import lru_cache
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from .project_manager import LeanProject

logger = logging.getLogger(__name__)

LEAN_CONTAINER_LABEL = "com.mytradingdesk.lean-backtest=true"
DEFAULT_LEAN_CONTAINER_MEMORY = "2g"
DEFAULT_LEAN_CONTAINER_CPUS = "2.0"
DEFAULT_LEAN_CONTAINER_PIDS_LIMIT = 512


DEFAULT_LEAN_IMAGE = "quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4"


def lean_image() -> str:
    return os.environ.get("LEAN_ENGINE_IMAGE", DEFAULT_LEAN_IMAGE).strip() or DEFAULT_LEAN_IMAGE


def lean_container_memory() -> str:
    value = os.environ.get("LEAN_CONTAINER_MEMORY", DEFAULT_LEAN_CONTAINER_MEMORY).strip().lower()
    return value if re.fullmatch(r"[1-9][0-9]*[bkmg]", value) else DEFAULT_LEAN_CONTAINER_MEMORY


def lean_container_cpus() -> str:
    raw = os.environ.get("LEAN_CONTAINER_CPUS", DEFAULT_LEAN_CONTAINER_CPUS).strip()
    try:
        value = float(raw)
    except ValueError:
        return DEFAULT_LEAN_CONTAINER_CPUS
    if not 0.25 <= value <= 64:
        return DEFAULT_LEAN_CONTAINER_CPUS
    return f"{value:g}"


def lean_container_pids_limit() -> int:
    raw = os.environ.get("LEAN_CONTAINER_PIDS_LIMIT", str(DEFAULT_LEAN_CONTAINER_PIDS_LIMIT)).strip()
    try:
        value = int(raw)
    except ValueError:
        return DEFAULT_LEAN_CONTAINER_PIDS_LIMIT
    return value if 64 <= value <= 4096 else DEFAULT_LEAN_CONTAINER_PIDS_LIMIT


def lean_container_name(run_id: str) -> str:
    safe = re.sub(r"[^a-zA-Z0-9_.-]+", "-", run_id.strip()).strip("-.") or "job"
    return f"mtd-lean-{safe}"[:128]


@dataclass
class LeanRun:
    """Lean 백테스트 실행 결과"""
    project: LeanProject
    success: bool
    output_dir: Path
    raw_result: Optional[Dict] = None
    error: Optional[str] = None
    duration_seconds: float = 0
    started_at: datetime = field(default_factory=datetime.now)
    finished_at: Optional[datetime] = None

    @property
    def result_json(self) -> Optional[Path]:
        """결과 JSON 파일 경로"""
        if not self.output_dir.exists():
            return None

        # Algorithm.json이 메인 결과 파일
        main_result = self.output_dir / "Algorithm.json"
        if main_result.exists():
            return main_result

        # 폴백: order, log, summary, monitor 제외한 첫 번째 json
        for f in self.output_dir.glob("*.json"):
            name_lower = f.name.lower()
            if not any(x in name_lower for x in ["order", "log", "summary", "monitor"]):
                return f

        return None

    @property
    def orders_json(self) -> Optional[Path]:
        """주문 내역 JSON 파일 경로"""
        if not self.output_dir.exists():
            return None

        for f in self.output_dir.glob("*order*.json"):
            return f

        return None

    @property
    def log_txt(self) -> Optional[Path]:
        """로그 파일 경로"""
        if not self.output_dir.exists():
            return None

        for f in self.output_dir.glob("*.log"):
            return f
        for f in self.output_dir.glob("*log*.txt"):
            return f

        return None

    def load_result(self) -> Dict:
        """결과 JSON 로드"""
        if self.raw_result:
            return self.raw_result

        result_file = self.result_json
        if result_file and result_file.exists():
            self.raw_result = json.loads(result_file.read_text(encoding="utf-8"))
            return self.raw_result

        return {}

    def get_statistics(self) -> Dict[str, Any]:
        """통계 추출"""
        result = self.load_result()
        return result.get("statistics", {})

    def get_trades(self) -> List[Dict]:
        """거래 내역 추출"""
        result = self.load_result()
        orders = result.get("orders", {})
        return list(orders.values()) if isinstance(orders, dict) else []

    def get_equity_curve(self) -> Dict[str, float]:
        """자산 곡선 추출"""
        result = self.load_result()
        charts = result.get("charts", {})

        strategy_equity = charts.get("Strategy Equity", {})
        series = strategy_equity.get("series", {})
        equity_series = series.get("Equity", {})
        values = equity_series.get("values", [])

        # Lean format: [timestamp, open, high, low, close]
        return {
            str(point[0]): point[4] if len(point) > 4 else point[1]
            for point in values if isinstance(point, list) and len(point) >= 2
        }


class LeanExecutor:
    """Lean Docker 실행기 (Lean CLI 불필요)"""

    @classmethod
    @lru_cache(maxsize=1)
    def _self_mounts(cls) -> Tuple[Tuple[Path, Path], ...]:
        """현재 컨테이너의 bind mount 정보를 호스트 경로 기준으로 로드"""
        container_id = os.environ.get("HOSTNAME", "").strip()
        if not container_id:
            return ()

        try:
            result = subprocess.run(
                ["docker", "inspect", container_id, "--format", "{{json .Mounts}}"],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=10,
                check=True,
            )
            mounts = json.loads(result.stdout or "[]")
        except Exception as exc:
            logger.debug("[Lean] self mount inspect skipped: %s", exc)
            return ()

        pairs: List[Tuple[Path, Path]] = []
        for mount in mounts:
            source = mount.get("Source")
            destination = mount.get("Destination")
            if not source or not destination:
                continue
            try:
                pairs.append((Path(destination).resolve(), Path(source).resolve()))
            except Exception:
                continue

        pairs.sort(key=lambda item: len(str(item[0])), reverse=True)
        return tuple(pairs)

    @classmethod
    def _host_path(cls, path: Path) -> Path:
        """컨테이너 내부 경로를 docker daemon이 이해할 수 있는 호스트 경로로 변환"""
        resolved = path.resolve()
        for container_path, host_path in cls._self_mounts():
            try:
                relative = resolved.relative_to(container_path)
            except ValueError:
                continue
            translated = (host_path / relative).resolve()
            logger.debug("[Lean] translated path %s -> %s", resolved, translated)
            return translated
        return resolved

    @classmethod
    def _remove_container(cls, container_name: str) -> None:
        """Force-remove one exact, run-owned container after a timeout."""
        try:
            subprocess.run(
                ["docker", "rm", "-f", container_name],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
        except (FileNotFoundError, subprocess.TimeoutExpired):
            logger.warning("[Lean] timed-out container cleanup failed: %s", container_name)

    @classmethod
    def cleanup_stale_containers(cls) -> int:
        """Recover labeled Lean containers left by a killed/restarted backend."""
        try:
            found = subprocess.run(
                ["docker", "ps", "-aq", "--filter", f"label={LEAN_CONTAINER_LABEL}"],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            ids = [item for item in found.stdout.split() if item]
            if found.returncode != 0 or not ids:
                return 0
            removed = subprocess.run(
                ["docker", "rm", "-f", *ids],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=60,
            )
            if removed.returncode != 0:
                logger.warning("[Lean] stale container cleanup returned %s", removed.returncode)
                return 0
            logger.info("[Lean] recovered %d stale containers", len(ids))
            return len(ids)
        except (FileNotFoundError, subprocess.TimeoutExpired) as exc:
            logger.debug("[Lean] stale container cleanup skipped: %s", exc)
            return 0

    @classmethod
    def run(
        cls,
        project: LeanProject,
        stream_logs: bool = False,
        timeout: int = 600,
    ) -> LeanRun:
        """Docker로 Lean 백테스트 실행

        Args:
            project: Lean 프로젝트
            stream_logs: 로그 스트리밍 여부
            timeout: 타임아웃 (초)

        Returns:
            LeanRun 결과 객체

        Raises:
            RuntimeError: 실행 실패 시
        """
        started_at = datetime.now()
        output_dir = project.output_dir
        output_dir.mkdir(parents=True, exist_ok=True)

        # 경로 (절대 경로로 변환)
        workspace = project.project_dir.parent.parent.resolve()
        project_path = project.project_dir.resolve()
        data_path = (workspace / "data").resolve()
        results_path = output_dir.resolve()
        config_path = (project_path / "lean-config.json").resolve()

        host_project_path = cls._host_path(project_path)
        host_data_path = cls._host_path(data_path)
        host_results_path = cls._host_path(results_path)
        host_config_path = cls._host_path(config_path)
        container_name = lean_container_name(project.run_id)

        # 디버깅: 경로 확인
        logger.info(f"[Lean] workspace: {workspace}")
        logger.info(f"[Lean] project_path: {project_path}")
        logger.info(f"[Lean] data_path: {data_path}")
        logger.info(f"[Lean] results_path: {results_path}")
        logger.info(f"[Lean] host_project_path: {host_project_path}")
        logger.info(f"[Lean] host_data_path: {host_data_path}")
        logger.info(f"[Lean] host_results_path: {host_results_path}")
        logger.info(f"[Lean] host_config_path: {host_config_path}")

        # 데이터 폴더 존재 확인
        if not data_path.exists():
            raise RuntimeError(f"데이터 폴더가 없습니다: {data_path}")

        symbol_props = data_path / "symbol-properties" / "symbol-properties-database.csv"
        if not symbol_props.exists():
            raise RuntimeError(f"symbol-properties-database.csv가 없습니다. setup_lean_data.sh 실행 필요: {symbol_props}")

        # Lean config.json 생성
        lean_config = {
            "algorithm-type-name": "Algorithm",
            "algorithm-language": "Python",
            "algorithm-location": "/Algorithm/main.py",
            "data-folder": "/Data",
            "results-destination-folder": "/Results",
            "debugging": False,
            "debugging-method": "LocalCmdLine",
            "log-handler": "ConsoleLogHandler",
            "messaging-handler": "QuantConnect.Messaging.Messaging",
            "job-queue-handler": "QuantConnect.Queues.JobQueue",
            "api-handler": "QuantConnect.Api.Api",
            "map-file-provider": "QuantConnect.Data.Auxiliary.LocalDiskMapFileProvider",
            "factor-file-provider": "QuantConnect.Data.Auxiliary.LocalDiskFactorFileProvider",
            "data-provider": "QuantConnect.Lean.Engine.DataFeeds.DefaultDataProvider",
            "object-store": "QuantConnect.Lean.Engine.Storage.LocalObjectStore",
            "data-aggregator": "QuantConnect.Lean.Engine.DataFeeds.AggregationManager",
            "environments": {
                "backtesting": {
                    "live-mode": False,
                    "setup-handler": "QuantConnect.Lean.Engine.Setup.BacktestingSetupHandler",
                    "result-handler": "QuantConnect.Lean.Engine.Results.BacktestingResultHandler",
                    "data-feed-handler": "QuantConnect.Lean.Engine.DataFeeds.FileSystemDataFeed",
                    "real-time-handler": "QuantConnect.Lean.Engine.RealTime.BacktestingRealTimeHandler",
                    "history-provider": "QuantConnect.Lean.Engine.HistoricalData.SubscriptionDataReaderHistoryProvider",
                    "transaction-handler": "QuantConnect.Lean.Engine.TransactionHandlers.BacktestingTransactionHandler"
                }
            },
            "environment": "backtesting"
        }

        config_path.write_text(json.dumps(lean_config, indent=2), encoding="utf-8")

        # Docker 명령어 구성
        cmd = [
            "docker", "run", "--rm",
            "--name", container_name,
            "--label", LEAN_CONTAINER_LABEL,
            "--network", "none",
            "--memory", lean_container_memory(),
            "--cpus", lean_container_cpus(),
            "--pids-limit", str(lean_container_pids_limit()),
            "-v", f"{host_project_path}:/Algorithm:ro",
            "-v", f"{host_data_path}:/Data:ro",
            "-v", f"{host_results_path}:/Results",
            "-v", f"{host_config_path}:/Lean/Launcher/bin/Debug/config.json:ro",
            lean_image(),
        ]

        logger.info(f"[Lean] Docker 실행: {project.run_id}")
        logger.debug(f"[Lean] 명령어: {' '.join(cmd)}")

        try:
            result = subprocess.run(
                cmd,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout,
            )

            finished_at = datetime.now()
            duration = (finished_at - started_at).total_seconds()
            stdout = (result.stdout or "") + (result.stderr or "")

            if result.returncode != 0:
                error_msg = f"Lean 백테스트 실패 (exit code: {result.returncode})\n{stdout[-2000:]}"
                logger.error(f"[Lean] {error_msg}")
                raise RuntimeError(error_msg)

            # 성공 결과 생성
            run = LeanRun(
                project=project,
                success=True,
                output_dir=output_dir,
                duration_seconds=duration,
                started_at=started_at,
                finished_at=finished_at,
            )

            run.load_result()

            logger.info(f"[Lean] 완료: {duration:.1f}초")
            return run

        except subprocess.TimeoutExpired:
            # Killing the docker CLI does not guarantee the daemon-side container
            # stops. The exact run name makes timeout recovery deterministic.
            cls._remove_container(container_name)
            error_msg = f"Lean 백테스트 타임아웃 ({timeout}초)"
            logger.error(f"[Lean] {error_msg}")
            raise RuntimeError(error_msg)

        except FileNotFoundError:
            error_msg = "Docker가 설치되지 않았습니다."
            logger.error(f"[Lean] {error_msg}")
            raise RuntimeError(error_msg)

    @classmethod
    def pull_image(cls, timeout: int = 1800) -> bool:
        """Lean Docker 이미지 다운로드"""
        try:
            logger.info(f"[Lean] Docker 이미지 다운로드 중: {lean_image()}")
            result = subprocess.run(
                ["docker", "pull", lean_image()],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout,
            )
            return result.returncode == 0
        except Exception as e:
            logger.error(f"[Lean] 이미지 다운로드 실패: {e}")
            return False

    @classmethod
    def check_docker(cls) -> bool:
        """Docker 실행 확인"""
        try:
            result = subprocess.run(
                ["docker", "info"],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=10,
            )
            return result.returncode == 0
        except (FileNotFoundError, subprocess.TimeoutExpired):
            pass

        return False

    @classmethod
    def check_image(cls) -> bool:
        """Lean 이미지 존재 확인"""
        try:
            result = subprocess.run(
                ["docker", "images", "-q", lean_image()],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=10,
            )
            return bool(result.stdout.strip())
        except Exception:
            return False
