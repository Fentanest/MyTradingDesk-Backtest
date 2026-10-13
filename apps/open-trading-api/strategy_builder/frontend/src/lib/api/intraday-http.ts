/** N16-only raw transport. Ordinary account/order/apiGet parsing is unchanged.
 * The owned response bytes are compacted in place before legacy DTO decoding;
 * response.json()/RawMessage reserialization cannot preserve future wire values. */
import { sourceBinding } from './intraday-generation';
import { wireProjection } from './intraday-json';
import { IntradayEvidenceCodec, type EvidenceResult } from './intraday-evidence';
import schema from '@/generated/intraday-evidence/intraday-evidence-v1.schema.json';
import usContract from '@/generated/intraday-evidence/us-session-contract.json';
import { apiGetResponse, type ApiRequestOptions } from './client';
export type IntradayDelivery = { verdict: EvidenceResult; producerReason: string | null };
export type IntradayCarrier = { intradayEvidence?: IntradayDelivery };
type Obj=Record<string,unknown>;
const codec=new IntradayEvidenceCodec(schema,usContract);
const keys=['intraday_evidence','intraday_evidence_result'];
export function unavailableDelivery(reason:string):IntradayDelivery{return {verdict:{status:'unavailable',reason,slots:[],window_complete:false,verified_prefix_end_ts:null,evidence:null,wire_json:null},producerReason:reason}}
const white=(b:number)=>b===32||b===9||b===10||b===13;
function quotedEnd(b:Uint8Array,i:number):number{if(b[i]!==34)throw Error('object key');for(i++;i<b.length;i++){if(b[i]===92){i++;continue}if(b[i]===34)return i+1}throw Error('unterminated string')}
function valueEnd(b:Uint8Array,i:number):number{if(i>=b.length)throw Error('missing value');if(b[i]===34)return quotedEnd(b,i);if(b[i]!==123&&b[i]!==91){while(i<b.length&&b[i]!==44&&b[i]!==125)i++;while(i>0&&white(b[i-1]))i--;return i};let depth=0;for(;i<b.length;i++){if(b[i]===34){i=quotedEnd(b,i)-1;continue}if(b[i]===123||b[i]===91)depth++;if(b[i]===125||b[i]===93)if(--depth===0)return i+1}throw Error('unterminated container')}
export function extractIntraday(bytes:Uint8Array):{base:Uint8Array;raw:string|null;producer:unknown;invalid:boolean;present:boolean}{
 let i=0;while(white(bytes[i]))i++;if(bytes[i++]!==123)throw Error('expected object');const fields:[number,number][]=[];const raw=new Map<string,string>();const seen=new Set<string>();let invalid=false,total=0;
 for(;;){while(white(bytes[i]))i++;if(bytes[i]===125){i++;break};const start=i,endKey=quotedEnd(bytes,i);const key=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes.subarray(i,endKey))) as string;i=endKey;while(white(bytes[i]))i++;if(bytes[i++]!==58)throw Error('colon');while(white(bytes[i]))i++;const startValue=i,end=valueEnd(bytes,i);if(end<=i)throw Error('value');
 if(keys.includes(key)){assertJSONSyntax(bytes.subarray(startValue,end));total+=end-startValue;if(seen.has(key)||total>2097152){invalid=true}else{try{raw.set(key,new TextDecoder('utf-8',{fatal:true}).decode(bytes.subarray(startValue,end)))}catch{invalid=true}};seen.add(key)}else fields.push([start,end]);i=end;while(white(bytes[i]))i++;if(bytes[i]===44){i++;let j=i;while(white(bytes[j]))j++;if(bytes[j]===125)throw Error('trailing comma');continue}if(bytes[i]===125){i++;break}throw Error('separator')}
 while(white(bytes[i]))i++;if(i!==bytes.length)throw Error('trailing bytes');let n=1;bytes[0]=123;fields.forEach(([start,end],index)=>{if(index)bytes[n++]=44;bytes.copyWithin(n,start,end);n+=end-start});bytes[n++]=125;
 let producer:unknown;const failure=raw.get(keys[1]);if(failure!==undefined){try{producer=wireProjection(failure,{type:"object",properties:{error:{type:"string"},evidence:{type:"null"}}})}catch{invalid=true}}
 return {base:bytes.subarray(0,n),raw:raw.get(keys[0])??null,producer,invalid:invalid||seen.size>1,present:seen.size>0};
}
function record(v:unknown):v is Obj{return v!==null&&typeof v==='object'&&!Array.isArray(v)}
export async function decodeIntradayHTTP<T>(bytes:Uint8Array,want:Record<string,string>={}):Promise<T & IntradayCarrier>{
 const split=extractIntraday(bytes);const base=JSON.parse(new TextDecoder().decode(split.base)) as T & IntradayCarrier;
 let delivery:IntradayDelivery;
 if(split.invalid)delivery=unavailableDelivery('invalid_evidence');
 else if(split.producer!==undefined){const p=split.producer;delivery=record(p)&&typeof p.error==='string'&&p.error.length>0&&'evidence'in p&&p.evidence===null?unavailableDelivery(p.error):unavailableDelivery('invalid_evidence')}
 else if(split.raw!==null){const verdict=await codec.decode(split.raw,null);delivery={verdict,producerReason:typeof verdict.evidence?.reason==='string'?verdict.evidence.reason:null};const id=verdict.evidence?.identity;if(record(id)&&Object.entries(want).some(([k,v])=>id[k]!==v))delivery=unavailableDelivery('identity_mismatch')}
 else delivery=unavailableDelivery('old_server_or_not_supported');
 const envelope=base as Record<string,unknown>;const evidence=delivery.verdict.evidence;
 if(evidence&&envelope.mode==='today'){
  const id=evidence.identity as Obj;const window=record(envelope.window)?envelope.window:{};const proof=record(envelope.calendar_proof)?envelope.calendar_proof:{};const generation=evidence.generation as Obj;
  if(Object.entries({symbol:envelope.symbol,venue:envelope.venue,trading_date:envelope.trading_date,from_ts:window.start_ts,to_ts:window.end_ts}).some(([key,value])=>id[key]!==value))delivery=unavailableDelivery('identity_mismatch');
  else if(generation.calendar!==proof.proof_id||generation.slot_contract!==envelope.candle_slot_contract_sha256||generation.source!==await sourceBinding(record(envelope.source_generation)?envelope.source_generation:{}))delivery=unavailableDelivery('generation_changed');
 }

 base.intradayEvidence=delivery;return base;
}
export async function apiGetIntraday<T>(path:string,want:Record<string,string>,options?:ApiRequestOptions):Promise<T & IntradayCarrier>{const response=await apiGetResponse(path,options);return decodeIntradayHTTP<T>(new Uint8Array(await response.arrayBuffer()),want)}

/** Grammar-only byte scanner: does not normalize unknown numbers, validate
 * Unicode scalar authority or allocate another full response tree. Those are
 * independent bounded metadata checks. Invalid JSON keeps the old parse error. */
function assertJSONSyntax(b:Uint8Array):void {
 let i=0;const stack=[0];
 const string=()=>{if(b[i++]!==34)throw Error('JSON string');for(;i<b.length;){const c=b[i++];if(c===34)return;if(c<32)throw Error('JSON control');if(c===92){const e=b[i++];if(e===117){for(let n=0;n<4;n++){const h=b[i++];if(!((h>=48&&h<=57)||(h>=65&&h<=70)||(h>=97&&h<=102)))throw Error('JSON escape')}}else if(![34,92,47,98,102,110,114,116].includes(e))throw Error('JSON escape')}}throw Error('JSON string end')};
 const digit=(n:number)=>n>=48&&n<=57;
 const value=()=>{const c=b[i];if(c===123){i++;stack.push(10);return}if(c===91){i++;stack.push(20);return}if(c===34){string();return}for(const token of ['true','false','null'])if(c===token.charCodeAt(0)){for(const ch of token)if(b[i++]!==ch.charCodeAt(0))throw Error('JSON literal');return}if(c===45)i++;if(b[i]===48)i++;else{if(!(b[i]>=49&&b[i]<=57))throw Error('JSON value');while(digit(b[i]))i++}if(b[i]===46){i++;if(!digit(b[i]))throw Error('JSON fraction');while(digit(b[i]))i++}if(b[i]===101||b[i]===69){i++;if(b[i]===43||b[i]===45)i++;if(!digit(b[i]))throw Error('JSON exponent');while(digit(b[i]))i++}};
 while(stack.length){while(white(b[i]))i++;const at=stack.length-1,state=stack[at];if(state===0){stack[at]=1;value()}else if(state===1){if(i!==b.length)throw Error('JSON trailing');stack.pop()}else if(state===10||state===11){if(state===10&&b[i]===125){i++;stack.pop()}else{string();stack[at]=12}}else if(state===12){if(b[i++]!==58)throw Error('JSON colon');stack[at]=13}else if(state===13){stack[at]=14;value()}else if(state===14){if(b[i]===125){i++;stack.pop()}else if(b[i++]===44)stack[at]=11;else throw Error('JSON object end')}else if(state===20||state===21){if(state===20&&b[i]===93){i++;stack.pop()}else{stack[at]=22;value()}}else if(state===22){if(b[i]===93){i++;stack.pop()}else if(b[i++]===44)stack[at]=21;else throw Error('JSON array end')}}
}
