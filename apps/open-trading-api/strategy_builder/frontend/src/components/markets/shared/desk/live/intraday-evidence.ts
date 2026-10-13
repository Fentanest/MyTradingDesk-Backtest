/** Evidence follows the same domain ownership as its candles. No live capture
 * authority is inferred from an HTTP response or a matching content hash. */
import type { DeskLiveDomain, DeskLiveOverlay } from './types';
export function domainEvidencePatch(domain:DeskLiveDomain,patch:DeskLiveOverlay):Partial<DeskLiveOverlay>{
 if(domain==='candles')return {candleEvidence:patch.candleEvidence??null};
 if(domain==='intraday')return {intradayEvidence:patch.intradayEvidence??null};
 return {};
}
export function clearSessionEvidence(overlay:DeskLiveOverlay):DeskLiveOverlay{
 const next={...overlay};delete next.candleEvidence;delete next.intradayEvidence;return next;
}
