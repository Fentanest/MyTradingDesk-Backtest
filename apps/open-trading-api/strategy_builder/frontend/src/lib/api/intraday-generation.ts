/** Versioned typed content bindings. Wire extras stay raw; source-member
 * canonicalization never reorders a candle or acquisition page array. */
type Obj = Record<string, unknown>;
const bytes = (s:string)=>new TextEncoder().encode(s);
const cmp=(a:string,b:string)=>{const x=bytes(a),y=bytes(b);for(let i=0;i<Math.min(x.length,y.length);i++)if(x[i]!==y[i])return x[i]-y[i];return x.length-y.length};
export function bindingEncoding(v:unknown):string {
 if(v===null)return 'N;';
 if(typeof v==='boolean')return v?'B1;':'B0;';
 if(typeof v==='string'){for(let i=0;i<v.length;i++){const n=v.charCodeAt(i);if(n>=0xd800&&n<=0xdbff){const m=v.charCodeAt(++i);if(!(m>=0xdc00&&m<=0xdfff))throw Error('invalid_binding_string')}else if(n>=0xdc00&&n<=0xdfff)throw Error('invalid_binding_string')};return `S${bytes(v).length}:${v};`}
 if(typeof v==='number'){if(!Number.isFinite(v))throw Error('invalid_binding_number');const d=new DataView(new ArrayBuffer(8));d.setFloat64(0,v===0?0:v,false);return 'D'+[...new Uint8Array(d.buffer)].map(b=>b.toString(16).padStart(2,'0')).join('')+';'}
 if(Array.isArray(v))return `A${v.length}:`+v.map(bindingEncoding).join('')+';';
 if(typeof v==='object'&&v){const o=v as Obj,keys=Object.keys(o).sort(cmp);return `O${keys.length}:`+keys.map(k=>bindingEncoding(k)+bindingEncoding(o[k])).join('')+';'}
 throw Error('invalid_binding_type');
}
export async function bindingHash(v:unknown):Promise<string>{return [...new Uint8Array(await crypto.subtle.digest('SHA-256',bytes(bindingEncoding(v))))].map(b=>b.toString(16).padStart(2,'0')).join('')}
export async function sourceBinding(g:Obj):Promise<string|null>{const groups:unknown[]=[];let total=0;for(const kind of ['store','provider','feed']){if(!Array.isArray(g[kind]))return null;const entries:string[][]=[];for(const e of g[kind] as Obj[]){if(!e||typeof e.venue!=='string'||!e.venue||typeof e.generation_id!=='string'||!e.generation_id)return null;entries.push([e.venue,e.generation_id])};entries.sort((a,b)=>cmp(a[0],b[0])||cmp(a[1],b[1]));total+=entries.length;groups.push([kind,entries])};try{return total?await bindingHash(['intraday-source.v1',groups]):null}catch{return null}}
export async function rowsBinding(rows:Obj[]):Promise<string>{const values=rows.map(r=>{const fields=[['ts','ts'],['o','open'],['h','high'],['l','low'],['c','close'],['v','volume']].map(([a,b])=>{const n=a in r?r[a]:r[b];if(typeof n!=='number'||!Number.isFinite(n)||a==='ts'&&(!Number.isSafeInteger(n)||n<=0))throw Error('invalid_binding_row');return n});const metadata:Obj={};for(const key of ['ts_end','date','local_date','local_time','session','source','finality','capture_coverage','unsettled'])if(key in r)metadata[key]=r[key];return [...fields,metadata]});return bindingHash(['intraday-rows.v1',values])}
export async function responseBinding(kind:string,e:Obj,rowsHash:string):Promise<string>{const g=e.generation as Obj;return bindingHash(['intraday-response.v1',kind,e.identity,[g.calendar,g.slot_contract,g.source,g.evidence,g.policy],rowsHash,e.fetch,[e.as_of_ts,e.data_as_of_ts,e.fetched_at_ts,e.fresh_until_ts,e.retry_after_ts],e.observation,[e.status,e.reason,e.slots,e.proofs,e.coverage,e.truncated,e.next_from_ts]])}
