# Track 9 생성물 판정은 저장소 루트 스크립트 한 곳이 소유한다. Makefile에
# 재생성 명령을 복제하는 방식은 validate-all과 순서가 갈라지므로 기각했다.
SHELL := /usr/bin/env bash
ROOT_DIR := ../..
COMPOSE := docker compose -f $(ROOT_DIR)/docker-compose.yml
BUILD_SCRIPT := $(ROOT_DIR)/scripts/build-images.sh

.PHONY: help up down build rebuild ps logs clean test check-generated-drift

help: ## 이 도움말 표시
	@awk 'BEGIN {FS = ":.*?## "} /^[a-zA-Z_-]+:.*?##/ { printf "  \033[36m%-12s\033[0m %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

build: ## 모든 이미지를 로컬 Docker 이미지로 빌드
	$(BUILD_SCRIPT)

up: ## 전체 스택 기동 (사전 빌드된 이미지 사용)
	$(COMPOSE) up -d

down: ## 전체 종료
	$(COMPOSE) down

rebuild: ## 캐시 없이 로컬 이미지 재빌드
	NO_CACHE=1 $(BUILD_SCRIPT)

ps: ## 상태 확인
	$(COMPOSE) ps

logs: ## 로그 follow (s=service)
	$(COMPOSE) logs -f $(s)

clean: ## 이미지+볼륨 모두 제거
	$(COMPOSE) down -v --rmi local

test-gateway: ## API gateway health 체크
	curl -fsS http://localhost:$${API_GATEWAY_PORT:-3097}/api/health | jq .

test-engine: ## Rust 엔진 health 체크
	curl -fsS http://localhost:$${CORE_ENGINE_PORT:-3098}/api/health | jq .

check-generated-drift: ## Track 9 생성물 전체 재생성 후 명시 허용목록 diff 검사
	$(ROOT_DIR)/scripts/check-generated-drift.py
