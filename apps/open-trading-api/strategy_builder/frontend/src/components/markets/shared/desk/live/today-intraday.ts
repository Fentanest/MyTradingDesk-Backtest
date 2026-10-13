/** U11 fixed server day, explicit resets, and elapsed-time midnight fence.
 * History is independent. Neither browser wall time nor a prior live curve is
 * a substitute for a newly failed/empty today response. A later response must
 * not postpone the earliest server midnight learned across request intervals. */
import { todayActualStart, type TodayMinuteResponse } from "../../../../../lib/api/today-minute";
import type { DeskIntraday, DeskIntradayPoint } from "../types";
import type { DeskDomainPatch } from "./types";

export function resetTodayIntraday(previous?: Partial<DeskIntraday>): Partial<DeskIntraday> {
  return {...previous, points: [], vwap: null, prevClose: null, today: null};
}
export function todayIntradayPatch(response: TodayMinuteResponse): DeskDomainPatch {
  let volume=0, weighted=0;
  const points: DeskIntradayPoint[]=response.candles.map((c,i)=>{
    const slot=response.expected_slots.find((s)=>s.ts===c.ts)!;
    const previous=i>0?response.expected_slots.find((s)=>s.ts===response.candles[i-1].ts):undefined;
    const plotTs=todayActualStart(slot,response.execution_windows);
    volume+=c.v;weighted+=c.c*c.v;
    return {t:new Date(c.ts*1000+9*3600000).toISOString().slice(11,16),value:c.c,volume:c.v,
      ts:c.ts,plotTs,tsEnd:slot.ts_end,gapBefore:!!previous&&previous.ts_end<plotTs,
      stale:c.stale===true,sourceAcquiredAt:c.source_acquired_at??null};
  });
  const notes:string[]=[];
  const reason = {available:"",before_open:"선택 거래 창 시작 전",closed_day:"확인된 휴장일",calendar_unavailable:"거래일·거래 창 확인 불가",no_data:"체결 데이터 미수신",partial:"일부 체결 데이터 확인 불가",fetch_failed:"당일 체결 데이터 조회 실패"}[response.window_status];
  if(reason) notes.push(reason);
  if(response.coverage_status==="partial") notes.push(`부분 기준 · 필수 ${response.coverage.required_count} / 확인 ${response.coverage.observed_count}`);
  if(response.feed_overlay_reason)notes.push("실시간 봉 수신 세대 확인 불가");
  const stalePoints=points.filter((point)=>point.stale);
  if(stalePoints.length) notes.push(`오래된 분봉 ${stalePoints.length}개 · 새 분봉과 구분 표시`);
  return {overlay:{intradayEvidence:response.intradayEvidence??null,intraday:{points,vwap:volume>0?weighted/volume:null,prevClose:null,
    today:{startTs:response.window.start_ts,endTs:response.window.end_ts,asOf:response.as_of,
      tradingDate:response.trading_date,coverage:response.coverage_status,status:response.window_status}}},partialNote:notes.join(" · ")};
}
export class TodayResponseFence {
  private acceptedAsOf=-Infinity;
  private minimumDate="";
  private boundaryAt=Infinity;
  private boundaryDate="";
  accept(asOf:string,date:string,monotonicMs:number,requestedAt=monotonicMs):boolean {
    this.expire(monotonicMs);
    const stamp=Date.parse(asOf);
    if(!Number.isFinite(stamp)||stamp<this.acceptedAsOf||date<this.minimumDate||!Number.isFinite(requestedAt)||requestedAt>monotonicMs)return false;
    if(this.boundaryDate!==""&&date>=this.boundaryDate) {
      this.minimumDate=date;
      this.boundaryAt=Infinity; // A server-confirmed next day replaces the old fence.
    }
    const nextMidnight=Date.parse(`${date}T00:00:00+09:00`)+86400000;
    // The server fixed as_of somewhere inside this request interval. Using
    // its beginning is conservative under latency and catches first-load
    // requests spanning midnight, without trusting the browser wall clock.
    this.boundaryAt=Math.min(this.boundaryAt,requestedAt+Math.max(0,nextMidnight-stamp));
    this.boundaryDate=new Date(nextMidnight+9*3600000).toISOString().slice(0,10);
    if(this.expire(monotonicMs))return false;
    this.acceptedAsOf=stamp;
    return true;
  }
  expire(monotonicMs:number):boolean {
    if(monotonicMs<this.boundaryAt)return false;
    this.minimumDate=this.boundaryDate;
    this.boundaryAt=Infinity;
    return true;
  }
  delay(monotonicMs:number):number {return this.boundaryAt-monotonicMs;}
}

export function todayPlot(points: DeskIntradayPoint[],window: DeskIntraday["today"],y:(value:number)=>number) {
  const valid=window?.startTs!=null&&window.endTs!=null&&window.endTs>window.startTs;
  const x=(i:number)=>valid?((points[i].plotTs??points[i].ts??window.startTs!)-window.startTs!)/(window.endTs!-window.startTs!)*100:i/Math.max(1,points.length-1)*100;
  const groups:number[][]=[];
  points.forEach((p,i)=>{if(i===0||valid&&p.gapBefore)groups.push([]);groups[groups.length-1].push(i);});
  return {x, paths:groups.map((g)=>g.map((i,j)=>`${j===0?"M":"L"}${x(i).toFixed(2)},${y(points[i].value).toFixed(2)}`).join(" ")),
    areas:groups.map((g)=>`${g.map((i,j)=>`${j===0?"M":"L"}${x(i).toFixed(2)},${y(points[i].value).toFixed(2)}`).join(" ")} L${x(g[g.length-1]).toFixed(2)},100 L${x(g[0]).toFixed(2)},100 Z`),
    singles:groups.filter((g)=>g.length===1).map((g)=>g[0])};
}
