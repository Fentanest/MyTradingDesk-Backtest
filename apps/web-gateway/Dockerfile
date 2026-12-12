# syntax=docker/dockerfile:1.7
#
# 단일 진입 게이트웨이. 빌드 컨텍스트는 리포 루트다 — 입구 페이지가
# `frontend-shared/src/design` 의 토큰을 그대로 써야 하기 때문이다.
# 여기만 색을 따로 두면 여섯 화면 중 입구만 갈라진다.
FROM nginx:1.27-alpine@sha256:65645c7bb6a0661892a8b03b89d0743208a18dd2f3f17a54ef4b76fb8e2f2a10

ARG VCS_REF="unversioned"
LABEL org.opencontainers.image.revision="${VCS_REF}"

COPY apps/web-gateway/nginx.conf /etc/nginx/conf.d/default.conf
COPY apps/web-gateway/html/ /usr/share/nginx/html/
COPY apps/open-trading-api/frontend-shared/src/design/ /usr/share/nginx/html/_gateway/design/

# 비-루트 실행: 8080 은 비특권 포트이고 볼륨 마운트가 없다. pid 는 쓰기 가능한 /tmp 로 옮기고,
# nginx 가 쓰는 캐시·로그·conf.d 만 nginx 소유로 둔다(`user` 지시어는 루트 전용이라 뺀다).
RUN sed -i -e '/^user  *nginx;/d' -e 's#^pid .*#pid /tmp/nginx.pid;#' /etc/nginx/nginx.conf \
 && chown -R nginx:nginx /var/cache/nginx /var/log/nginx /etc/nginx/conf.d
USER nginx

EXPOSE 8080

HEALTHCHECK --interval=20s --timeout=5s --retries=5 --start-period=10s \
  CMD wget -q -O /dev/null http://127.0.0.1:8080/ || exit 1
