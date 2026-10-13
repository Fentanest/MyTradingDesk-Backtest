FROM golang:1.22-alpine AS build
WORKDIR /src/ls-coordinator
COPY ls-coordinator/go.mod ./
COPY order-guard-go/ /src/order-guard-go/
COPY ls-coordinator/*.go ./
RUN CGO_ENABLED=0 GOOS=linux go build -trimpath -ldflags="-s -w" -o /out/ls-coordinator .

FROM alpine:3.20
ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"
RUN apk add --no-cache ca-certificates tzdata
ENV TZ=Asia/Seoul
COPY --from=build /out/ls-coordinator /usr/local/bin/ls-coordinator
COPY contracts/temporary-order-policy.json /app/contracts/temporary-order-policy.json
EXPOSE 2996
ENTRYPOINT ["ls-coordinator"]
