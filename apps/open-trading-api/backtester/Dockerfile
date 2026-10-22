FROM docker:cli AS docker-cli

FROM python:3.14-slim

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
COPY --from=docker-cli /usr/local/libexec/docker/cli-plugins /usr/local/libexec/docker/cli-plugins

COPY pyproject.toml README.md ./
COPY kis_backtest ./kis_backtest
COPY kis_mcp ./kis_mcp
COPY lean_backend ./lean_backend
COPY templates ./templates
COPY scripts ./scripts
COPY start.sh ./start.sh
COPY .env.example ./.env.example

RUN pip install --upgrade pip \
    && pip install -e .

ENV PORT=8002 \
    DATA_ROOT=/app/data \
    TRADING_API_GATEWAY_URL=http://api-gateway:2997 \
    LEAN_WORKSPACE_ROOT=/app/data/workspace/lean

EXPOSE 8002

CMD ["uvicorn", "lean_backend.app:app", "--host", "0.0.0.0", "--port", "8002"]
