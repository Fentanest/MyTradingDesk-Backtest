from __future__ import annotations

from lean_codegen_generate_call_support import generate_code
from lean_codegen_test_support import build_generator


def render_generated_code(interval: str) -> str:
    generator = build_generator(interval)
    return generate_code(generator)
