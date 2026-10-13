---
name: mtd-react-next-review
description: mytradingdesk의 변경된 React·Next.js 화면에서 실시간 구독·상태·렌더링·캐시·공용 컴포넌트 영향을 구현하거나 검토할 때 사용한다. 전역 최적화나 재설계로 확대하지 않는다.
metadata:
  version: "1.0.0"
  author: mytradingdesk
---

# 거래 프론트 React·Next.js 검토

[공통 규칙](../../../PROJECT_RULES.md)의 세션 무결성·UI 원칙과 [생성물 정책](../../../docs/generated-code-policy.md)을 먼저 적용한다. 이 스킬은 외부 Vercel 가이드의 설치본이 아닌 저장소 전용 점검 절차다.

## 실제 경계 확인

- 변경 앱의 package.json·next.config·호출 컴포넌트를 읽어 실제 React/Next 버전과 server/client 경계를 확인한다. 다른 프로젝트의 서버 기능 제외 규칙을 복사하지 않는다.
- strategy_builder/frontend, backtester/frontend와 [공용 원본](../../../apps/open-trading-api/frontend-shared/src)의 사용 관계를 확인한다. generated/frontend-shared 사본을 직접 수정하지 않는다.
- 구독·이벤트·캐시 키에 시장/종목/세션/주기 문맥이 어떻게 전달되는지 추적한다. 세션 전환 뒤 늦게 온 응답·재접속·초기 snapshot이 새 선택을 덮는지 관련 경로에서 확인한다.

## 변경에 맞는 검토

차트·호가의 고빈도 갱신에서 불필요한 전체 렌더링, 중복 구독, effect cleanup·취소 누락, 오래된 closure, server/client 간 직렬화·시각 해석을 확인한다. 상태 소유권을 분명히 하되 훅을 기계적으로 잘게 나누지 않는다.
메모이제이션·공용 캐시가 세션을 합치거나 결손을 숨기지 않는지 확인한다. 브라우저 접속 시점 데이터로 당일 봉을 새로 조립하는 최적화를 제안하지 않는다. 번들·성능 개선은 실제 측정 또는 해당 코드 경로 근거가 있을 때만 포함한다.
토큰·테마·네비게이션 변경은 공용 소비자를 추적하고 모바일·다중 UI 영향도 선정한다. 새로운 프레임워크 기능 사용법이 필요하면 해당 버전 공식 문서를 확인하고 가용성을 추측하지 않는다.

## 결과

위치·발생 조건·사용자 영향·확인 근거와 필요한 국소 검사만 남긴다. [검증 안내](../../../docs/verification-guide.md)의 기존 프론트 테스트와 필요한 브라우저 재현으로 연결한다. 코드 결함·성능 가설·취향 권고를 구분하고 무관한 전체 리팩터링을 시작하지 않는다.
