# syntax=docker/dockerfile:1.7
FROM golang:1.22-alpine AS builder

RUN apk add --no-cache git ca-certificates tzdata

WORKDIR /src/api-gateway-go
ENV GOPROXY=https://proxy.golang.org,direct
ENV GOSUMDB=sum.golang.org

# go.mod 와 go.sum 만 먼저 복사해 의존성 레이어를 고정
COPY api-gateway-go/go.mod api-gateway-go/go.sum* ./
COPY order-guard-go/ /src/order-guard-go/
RUN go mod download

# 소스 복사
COPY api-gateway-go/ ./

# 정적 바이너리 빌드
RUN CGO_ENABLED=0 GOOS=linux GOARCH=amd64 \
    go build -mod=readonly -ldflags="-w -s" -o api-gateway .

# 런타임 이미지
FROM alpine:3.20

ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"
ENV IMAGE_REVISION=${VCS_REF}

RUN apk add --no-cache ca-certificates tzdata
ENV TZ=Asia/Seoul

WORKDIR /app
COPY --from=builder /src/api-gateway-go/api-gateway ./
COPY contracts/temporary-order-policy.json /app/contracts/temporary-order-policy.json
COPY contracts/cost-pricing-defaults.json /app/contracts/cost-pricing-defaults.json
COPY contracts/candle-slot-contract.json contracts/domestic-session-contract.json contracts/us-session-contract.json /app/contracts/
COPY contracts/candle-slot-fixtures.json /app/contracts/
# C2 native official replay: reviewed semantics plus the bound wire schema.
COPY contracts/official-calendar-v1.schema.json /app/contracts/
COPY contracts/fixtures/official-calendar/catalog.json contracts/fixtures/official-calendar/source-manifest.json /app/contracts/fixtures/official-calendar/
COPY contracts/intraday-evidence-v1.schema.json contracts/generated/intraday-evidence-policy-v1.json /app/contracts/
COPY contracts/index-observation-v1.schema.json /app/contracts/
COPY docker/runtime-entrypoint.sh /usr/local/bin/runtime-entrypoint.sh
COPY backtester/templates /opt/mytradingdesk/default-templates

RUN chmod +x /usr/local/bin/runtime-entrypoint.sh

EXPOSE 2997
ENTRYPOINT ["/usr/local/bin/runtime-entrypoint.sh"]
CMD ["./api-gateway"]
