# N1: version the collector together with its reviewed calendar proof inputs.
# Pulling mutable host scripts alone cannot identify the deployed reader/writer.
FROM python:3.14-slim@sha256:03d49e06b761277805c529646a538515c22d7b1e2240fc62b704b0e027a2ae2e
ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"
ENV IMAGE_REVISION=${VCS_REF} PYTHONDONTWRITEBYTECODE=1 CANDLE_SLOT_CONTRACT_DIR=/app/contracts
WORKDIR /app
COPY scripts/nxt-archive.py scripts/nxt-archive-daily.py scripts/nxt-roster-build.py scripts/nxt_calendar.py scripts/krx_calendar.py scripts/official_calendar.py scripts/_calendar_transport.py /app/scripts/
COPY scripts/_mtd_common /app/scripts/_mtd_common/
COPY apps/open-trading-api/contracts/candle-slot-contract.json apps/open-trading-api/contracts/domestic-session-contract.json apps/open-trading-api/contracts/us-session-contract.json /app/contracts/
COPY apps/open-trading-api/contracts/fixtures/nxt-calendar /app/contracts/fixtures/nxt-calendar/
COPY apps/open-trading-api/contracts/official-calendar-v1.schema.json /app/contracts/
COPY apps/open-trading-api/contracts/fixtures/official-calendar /app/contracts/fixtures/official-calendar/
RUN groupadd -g 1000 app && useradd -m -u 1000 -g 1000 -s /usr/sbin/nologin app \
    && mkdir -p /app/data && chown -R 1000:1000 /app
USER 1000:1000
STOPSIGNAL SIGTERM
CMD ["python3", "/app/scripts/nxt-archive-daily.py", "--archive-root", "/app/data/archive", "--candle-root", "/app/data/candle-store", "--diagnostics-root", "/app/data/diagnostics/nxt-archiver"]
