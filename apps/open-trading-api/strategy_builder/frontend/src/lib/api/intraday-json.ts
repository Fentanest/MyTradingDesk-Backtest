/** N16 wire-only projector. Integer tokens are checked before binary64 parsing.
 * Unknown values are syntax checked but not interpreted; raw wire owns them.
 * No global JSON behavior, precision feature, or production serializer changes. */
type S = {
  $ref?: string;
  $defs?: Record<string, S>;
  anyOf?: S[];
  type?: string | string[];
  properties?: Record<string, S>;
  items?: S;
  [key: string]: unknown;
};
type Node = { raw: string; entries?: [string, Node][]; items?: Node[] };
export function exactInteger(raw: string): number {
  const m = /^(-?)([0-9]+)(?:\.([0-9]+))?(?:[eE]([+-]?)([0-9]+))?$/.exec(raw);
  if (!m) throw Error("integer token");
  let exponent = 0;
  for (const ch of m[5] ?? "") exponent = Math.min(3000000, exponent * 10 + Number(ch));
  if (m[4] === "-") exponent = -exponent;
  let digits = (m[2] + (m[3] ?? "")).replace(/^0+/, "");
  if (!digits) return 0;
  const shift = exponent - (m[3]?.length ?? 0);
  if (shift < 0) {
    const cut = -shift;
    if (cut >= digits.length || !/^0*$/.test(digits.slice(-cut))) throw Error("noninteger token");
    digits = digits.slice(0, -cut);
  } else {
    if (digits.length + shift > 16) throw Error("unsafe integer");
    digits += "0".repeat(shift);
  }
  if (digits.length > 16 || digits.length === 16 && digits > "9007199254740991") throw Error("unsafe integer");
  return (m[1] ? -1 : 1) * Number(digits);
}
function syntax(raw: string): Node {
  let i = 0;
  const ws = () => { while (/^[\x20\t\r\n]$/.test(raw[i] ?? "")) i++; };
  const string = () => {
    const start = i++;
    while (i < raw.length) { if (raw[i++] === '"') {
      const value: string = JSON.parse(raw.slice(start, i));
      for (let j=0;j<value.length;j++) { const n=value.charCodeAt(j); if(n>=0xd800&&n<=0xdbff){const low=value.charCodeAt(++j);if(!(low>=0xdc00&&low<=0xdfff))throw Error("unpaired surrogate");}else if(n>=0xdc00&&n<=0xdfff)throw Error("unpaired surrogate"); }
      return value;
    } if (raw[i-1] === "\\") i++; }
    throw Error("unterminated string");
  };
  const value = (depth: number): Node => {
    ws();
    if (depth > 128 || depth === 128 && (raw[i] === "{" || raw[i] === "[")) throw Error("JSON nesting");
    const start = i;
    if (raw[i] === '{') {
      i++; ws(); const entries: [string,Node][] = [];
      if (raw[i] !== '}') for (;;) {
        if (raw[i] !== '"') throw Error("object key"); const key=string();ws();if(raw[i++]!==':')throw Error("colon");entries.push([key,value(depth+1)]);ws();if(raw[i]!==',')break;i++;ws();
      }
      if(raw[i++]!=='}')throw Error("object end");return {raw:raw.slice(start,i),entries};
    }
    if (raw[i] === '[') { i++;ws();const items:Node[]=[];if(raw[i]!==']')for(;;){items.push(value(depth+1));ws();if(raw[i]!==',')break;i++;}if(raw[i++]!==']')throw Error("array end");return {raw:raw.slice(start,i),items}; }
    if (raw[i] === '"') string();
    else { const token=/^(?:-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?|true|false|null)/.exec(raw.slice(i));if(!token)throw Error("value");i+=token[0].length; }
    return {raw:raw.slice(start,i)};
  };
  const node=value(0);ws();if(i!==raw.length)throw Error("trailing JSON");return node;
}
export function wireProjection(raw: string, schema: S): S {
  const root=syntax(raw);
  const project = (node: Node, shape: S): unknown => {
    if(shape.$ref)shape=schema.$defs![shape.$ref.split('/').at(-1)!];
    if(shape.anyOf){for(const candidate of shape.anyOf){try{return project(node,candidate);}catch{}}throw Error("union type");}
    const types=Array.isArray(shape.type)?shape.type:[shape.type];
    if(node.raw==='null'){if(types.includes('null'))return null;throw Error("null type");}
    if(node.entries){if(!types.includes('object'))throw Error("object type");const result:Record<string, unknown>={};const seen=new Set<string>();for(const [key,v]of node.entries){if(Object.hasOwn(shape.properties??{},key)){if(seen.has(key))throw Error("duplicate semantic key");seen.add(key);result[key]=project(v,shape.properties![key]);}}return result;}
    if(node.items){if(!types.includes('array'))throw Error("array type");return node.items.map(x=>project(x,shape.items!));}
    if(node.raw[0]==='"'){if(!types.includes('string'))throw Error("string type");return JSON.parse(node.raw);}
    if(node.raw==='true'||node.raw==='false'){if(!types.includes('boolean'))throw Error("bool type");return node.raw==='true';}
    if(!types.includes('integer'))throw Error("number type");return exactInteger(node.raw);
  };
  if(!root.entries)throw Error("envelope object");
  const versions=root.entries.filter(([k])=>k==='schema_version');if(versions.length>1)throw Error("duplicate version");
  if(versions.length){const version=exactInteger(versions[0][1].raw);if(version>1)return {schema_version:version};}
  return project(root,schema) as S;
}
