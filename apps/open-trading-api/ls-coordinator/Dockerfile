FROM golang:1.22-alpine@sha256:1699c10032ca2582ec89a24a1312d986a3f094aed3d5c1147b19880afe40e052 AS build
WORKDIR /src/ls-coordinator
COPY ls-coordinator/go.mod ./
COPY pkg/svckit/ /src/pkg/svckit/
COPY ls-coordinator/*.go ./
RUN CGO_ENABLED=0 GOOS=linux go build -trimpath -ldflags="-s -w" -o /out/ls-coordinator .

FROM alpine:3.20@sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc
ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"
RUN apk add --no-cache ca-certificates tzdata
ENV TZ=Asia/Seoul
COPY --from=build /out/ls-coordinator /usr/local/bin/ls-coordinator
# BT #97-b: 비-루트 실행. 쓰기 경로는 compose 가 마운트하는 /app/data 하나.
RUN addgroup -g 1000 app && adduser -D -H -u 1000 -G app app \
    && mkdir -p /app/data && chown 1000:1000 /app/data
USER 1000:1000
EXPOSE 2996
ENTRYPOINT ["ls-coordinator"]
