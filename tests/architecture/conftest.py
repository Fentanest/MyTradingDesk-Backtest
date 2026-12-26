"""아키텍처 계약 파일의 설명형 파일명을 pytest 디렉터리 수집에 연결한다.

이 디렉터리는 오래전부터 ``compose_contracts.py``처럼 ``test_`` 접두사 없는
설명형 파일명을 사용한다. 파일이나 ``*.py``를 명시하면 pytest가 initial path로
수집하지만, 디렉터리만 넘기면 기본 ``test_*.py`` 규약 때문에 0건이 된다.
기본 test_ 파일은 pytest에 맡기고 설명형 파일만 이 훅이 수집한다. 명시 파일·glob도 pytest
기본 수집기에 맡겨 같은 테스트가 두 번 실행되지 않게 한다.
"""

from pathlib import Path

import pytest


ARCHITECTURE_DIR = Path(__file__).parent.resolve()


def pytest_collect_file(
    file_path: Path,
    parent: pytest.Collector,
) -> pytest.Module | None:
    if (
        file_path.parent.resolve() != ARCHITECTURE_DIR
        or file_path.suffix != ".py"
        or file_path.name in {"__init__.py", "conftest.py"}
        or file_path.name.startswith("_")
        or file_path.name.startswith("test_")
        or parent.session.isinitpath(file_path)
    ):
        return None
    return pytest.Module.from_parent(parent, path=file_path)
