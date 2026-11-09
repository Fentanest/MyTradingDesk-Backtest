export const HANDOFF_KEY = "backtest:strategy-handoff:v1";
const TTL = 30 * 60 * 1000;
export async function sourceHash(source: string): Promise<string> {
  return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(source))), b => b.toString(16).padStart(2, "0")).join("");
}
export async function writeHandoff(storage: Pick<Storage, "getItem" | "setItem" | "removeItem">, yaml: string, name: string, unsaved: boolean) {
  storage.setItem(HANDOFF_KEY, JSON.stringify({ version: 1, yaml, name, unsaved, hash: await sourceHash(yaml), createdAt: Date.now() }));
}
export async function consumeHandoff(storage: Pick<Storage, "getItem" | "setItem" | "removeItem">) {
  const raw = storage.getItem(HANDOFF_KEY); storage.removeItem(HANDOFF_KEY);
  try {
    const value = JSON.parse(raw ?? "null");
    if (value?.version !== 1 || typeof value.yaml !== "string" || !value.yaml || typeof value.name !== "string" || typeof value.unsaved !== "boolean" || typeof value.createdAt !== "number" || Date.now() - value.createdAt > TTL || value.createdAt > Date.now() + 5000 || await sourceHash(value.yaml) !== value.hash) throw new Error();
    return value as { yaml: string; name: string; unsaved: boolean; hash: string };
  } catch { throw new Error("전략을 이어받지 못했습니다. 편집기에서 다시 보내 주세요."); }
}
