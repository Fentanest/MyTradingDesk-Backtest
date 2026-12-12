# syntax=docker/dockerfile:1.7
FROM rust:1.95-slim-bookworm@sha256:d7482085ff5b415f84dba5647ae71606650bdef00db7aeb69f4b3d170c3e4082 AS builder

# reqwest는 rustls-tls 사용 (openssl 빌드 의존성 제거)
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /usr/src/app

# 1단계: 의존성 캐시용 더미 빌드 (Cargo.toml 변경 시에만 재실행)
COPY core-engine-rust/Cargo.toml core-engine-rust/Cargo.lock ./
RUN mkdir -p src \
    && echo "fn main() {}" > src/main.rs \
    && for f in ws parser indicators state dsl candle strategy master kis_rest kis_ws kis_auth kis_config; do : > src/$f.rs; done \
    && cargo build --release --locked --bin core-engine-rust \
    && rm -rf src target/release/deps/core_engine_rust* target/release/core-engine-rust*

# 2단계: 실제 소스 복사 후 빌드
COPY contracts/candle-ingestion-seed-manifest.json /usr/src/contracts/candle-ingestion-seed-manifest.json
COPY contracts/index-us-t3518-repairs.json /usr/src/contracts/index-us-t3518-repairs.json
COPY contracts/provider-row-exceptions.json /usr/src/contracts/provider-row-exceptions.json
COPY contracts/domestic-session-contract.json /usr/src/contracts/domestic-session-contract.json
COPY contracts/us-minute-supply-policy-v1.json /usr/src/contracts/us-minute-supply-policy-v1.json
# 백테스트 비용 기본표·사용자 오류 안내표(LEAN 과 같은 파일, costs.rs·backtest_api.rs 가 include_str! 로 포함)
COPY backtester/lean_backend/backtest_cost_defaults.json /usr/src/backtester/lean_backend/backtest_cost_defaults.json
COPY backtester/lean_backend/backtest_user_errors.json /usr/src/backtester/lean_backend/backtest_user_errors.json
COPY core-engine-rust/src ./src
RUN find src -name "*.rs" -exec touch {} + \
    && cargo build --release --locked --bin core-engine-rust

# 런타임 이미지
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e

ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"
ENV IMAGE_REVISION=${VCS_REF}

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tzdata wget util-linux \
    && rm -rf /var/lib/apt/lists/*

ENV TZ=Asia/Seoul
WORKDIR /app

COPY --from=builder /usr/src/app/target/release/core-engine-rust .
COPY core-engine-rust/src/backtester/fonts/OFL.txt /app/licenses/NanumGothic-OFL.txt
COPY contracts/candle-slot-contract.json contracts/domestic-session-contract.json contracts/us-session-contract.json contracts/us-broker-order-window-contract.json contracts/us-daily-settlement-contract.json contracts/calendar-projection-contract.json /app/contracts/
COPY contracts/candle-slot-fixtures.json /app/contracts/
# C2 native official replay: reviewed semantics plus the bound wire schema.
COPY contracts/official-calendar-v1.schema.json /app/contracts/
COPY contracts/fixtures/official-calendar/catalog.json contracts/fixtures/official-calendar/source-manifest.json /app/contracts/fixtures/official-calendar/
COPY contracts/intraday-evidence-v1.schema.json contracts/generated/intraday-evidence-policy-v1.json /app/contracts/
COPY contracts/index-observation-v1.schema.json /app/contracts/
COPY docker/runtime-entrypoint.sh /usr/local/bin/runtime-entrypoint.sh
COPY backtester/templates /opt/mytradingdesk/default-templates
COPY backtester/default-templates-legacy.sha256 /opt/mytradingdesk/default-templates-legacy.sha256

RUN command -v sha256sum && command -v flock && chmod +x /usr/local/bin/runtime-entrypoint.sh \
    && groupadd -g 1000 app && useradd -m -u 1000 -g 1000 -s /usr/sbin/nologin app \
    && mkdir -p /app/data && chown -R 1000:1000 /app /opt/mytradingdesk
USER 1000:1000

EXPOSE 2998
ENTRYPOINT ["/usr/local/bin/runtime-entrypoint.sh"]
CMD ["./core-engine-rust"]
