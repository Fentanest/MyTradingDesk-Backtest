# syntax=docker/dockerfile:1.7
FROM golang:1.22-alpine@sha256:1699c10032ca2582ec89a24a1312d986a3f094aed3d5c1147b19880afe40e052 AS builder

RUN apk add --no-cache git ca-certificates tzdata

WORKDIR /src/api-gateway-go
ENV GOPROXY=https://proxy.golang.org,direct
ENV GOSUMDB=sum.golang.org

# go.mod 와 go.sum 만 먼저 복사해 의존성 레이어를 고정
COPY api-gateway-go/go.mod api-gateway-go/go.sum* ./
COPY pkg/svckit/ /src/pkg/svckit/
RUN go mod download

# 소스 복사
COPY api-gateway-go/ ./

# 정적 바이너리 빌드
ARG TARGETARCH
RUN CGO_ENABLED=0 GOOS=linux GOARCH=${TARGETARCH:-amd64} \
    go build -mod=readonly -ldflags="-w -s" -o api-gateway .

# 런타임 이미지
FROM alpine:3.20@sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc

ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"
ENV IMAGE_REVISION=${VCS_REF}

RUN apk add --no-cache ca-certificates tzdata flock
ENV TZ=Asia/Seoul

WORKDIR /app
COPY --from=builder /src/api-gateway-go/api-gateway ./
COPY contracts/candle-slot-contract.json contracts/domestic-session-contract.json contracts/us-session-contract.json contracts/calendar-projection-contract.json /app/contracts/
COPY contracts/candle-slot-fixtures.json /app/contracts/
# C2 native official replay: reviewed semantics plus the bound wire schema.
COPY contracts/official-calendar-v1.schema.json /app/contracts/
COPY contracts/fixtures/official-calendar/catalog.json contracts/fixtures/official-calendar/source-manifest.json /app/contracts/fixtures/official-calendar/
COPY contracts/index-observation-v1.schema.json /app/contracts/
COPY backtester/lean_backend/backtest_engine_capabilities.json /app/contracts/
COPY docker/runtime-entrypoint.sh /usr/local/bin/runtime-entrypoint.sh
COPY backtester/templates /opt/mytradingdesk/default-templates
COPY backtester/default-templates-legacy.sha256 /opt/mytradingdesk/default-templates-legacy.sha256

RUN command -v sha256sum && command -v flock && chmod +x /usr/local/bin/runtime-entrypoint.sh \
    && addgroup -g 1000 app && adduser -D -H -u 1000 -G app app \
    && mkdir -p /app/data && chown -R 1000:1000 /app /opt/mytradingdesk
USER 1000:1000

EXPOSE 2997
ENTRYPOINT ["/usr/local/bin/runtime-entrypoint.sh"]
CMD ["./api-gateway"]
