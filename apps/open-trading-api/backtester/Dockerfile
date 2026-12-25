FROM docker:cli@sha256:7033d6e9290fd5ef08d3844decb87257ec87670a62865d5be57f8fa10bbb3a08 AS docker-cli

FROM rust:1.95-slim-bookworm@sha256:d7482085ff5b415f84dba5647ae71606650bdef00db7aeb69f4b3d170c3e4082 AS core-builder

RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /usr/src/app
COPY core-engine-rust/Cargo.toml core-engine-rust/Cargo.lock ./

# 1단계: 의존성 캐시용 더미 빌드 (Cargo.toml 변경 시에만 재실행)
# core-engine-rust/Dockerfile 의 core-builder 캐시 레이어와 동일한 계약이다.
RUN mkdir -p src \
    && echo "fn main() {}" > src/main.rs \
    && for f in ws parser indicators state dsl candle strategy master kis_rest kis_ws kis_auth kis_config; do : > src/$f.rs; done \
    && cargo build --release --locked --bin core-engine-rust \
    && rm -rf src target/release/deps/core_engine_rust* target/release/core-engine-rust*

# 2단계: 실제 계약·소스 복사 후 빌드
COPY contracts/candle-ingestion-seed-manifest.json /usr/src/contracts/candle-ingestion-seed-manifest.json
COPY contracts/index-us-t3518-repairs.json /usr/src/contracts/index-us-t3518-repairs.json
COPY contracts/provider-row-exceptions.json /usr/src/contracts/provider-row-exceptions.json
COPY contracts/domestic-session-contract.json /usr/src/contracts/domestic-session-contract.json
COPY contracts/us-minute-supply-policy-v1.json /usr/src/contracts/us-minute-supply-policy-v1.json
COPY backtester/lean_backend/backtest_cost_defaults.json /usr/src/backtester/lean_backend/backtest_cost_defaults.json
COPY backtester/lean_backend/backtest_user_errors.json /usr/src/backtester/lean_backend/backtest_user_errors.json
COPY core-engine-rust/src ./src
RUN find src -name "*.rs" -exec touch {} + \
    && cargo build --release --locked --bin core-engine-rust

FROM python:3.14-slim@sha256:03d49e06b761277805c529646a538515c22d7b1e2240fc62b704b0e027a2ae2e

ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=docker-cli /usr/local/bin/docker /usr/local/bin/docker
COPY --from=core-builder /usr/src/app/target/release/core-engine-rust /usr/local/bin/core-engine-rust
COPY --from=docker-cli /usr/local/libexec/docker/cli-plugins /usr/local/libexec/docker/cli-plugins

COPY backtester/pyproject.toml backtester/README.md ./
COPY backtester/kis_backtest ./kis_backtest
COPY backtester/kis_mcp ./kis_mcp
COPY backtester/lean_backend ./lean_backend
COPY backtester/templates ./templates
COPY backtester/scripts ./scripts
COPY backtester/start.sh ./start.sh
COPY backtester/.env.example ./.env.example

RUN pip install --upgrade pip \
    && pip install -e .

# BT #97-b: 비-루트 실행. docker.sock 접근은 compose group_add(DOCKER_GID)로 준다.
RUN groupadd -g 1000 app && useradd -m -u 1000 -g 1000 -s /usr/sbin/nologin app \
    && mkdir -p /app/data && chown -R 1000:1000 /app
USER 1000:1000

ENV CORE_ENGINE_PREPARE_BIN=/usr/local/bin/core-engine-rust \
    PORT=8002 \
    DATA_ROOT=/app/data \
    TRADING_API_GATEWAY_URL=http://api-gateway:2997 \
    LEAN_WORKSPACE_ROOT=/app/data/workspace/lean

EXPOSE 8002

CMD ["uvicorn", "lean_backend.app:app", "--host", "0.0.0.0", "--port", "8002"]
