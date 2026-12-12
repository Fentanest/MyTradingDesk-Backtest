import Link from "next/link";

export default function NotFound() {
  return (
    <main className="ds-stack" style={{ padding: 24 }}>
      <h1 className="ds-prose-title">페이지를 찾을 수 없습니다</h1>
      <p>주소가 바뀌었거나 존재하지 않는 화면입니다.</p>
      <Link className="ds-btn ds-btn--utility" href="/backtest">백테스트로 이동</Link>
    </main>
  );
}
