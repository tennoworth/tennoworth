// The page side of rust/market-domain-web: the view rules of market-domain,
// compiled to wasm32 and instantiated once before anything renders, so the
// rules are plain synchronous calls inside $derived. main.ts fetches the
// module and awaits startNative() before any surface mounts; the prerender and
// the unit suite hand its bytes to installNative().
//
// Two kinds of export: rules over plain numbers are wasm functions of numbers;
// rules over snapshot objects go through `call`, a JSON request in wasm
// memory (contracts/generated/web.ts types both ends).
import type { JsNumber, WebRequest, WebResponse } from '../contracts/generated/web';

interface WebExports {
  memory: WebAssembly.Memory;
  web_alloc(len: number): number;
  web_free(ptr: number, len: number): void;
  web_call(ptr: number, len: number): number;
  web_result_len(): number;
  web_crowd_ask(price: number, lot: number, ask: number, low5: number, low20: number, sells: number): number;
  web_slow_to_sell(volume48h: number): number;
  web_sale_value(lowSell: number, avg: number, volume48h: number, medianNow: number, median90d: number, thinMedian: number): number;
  web_delta_pct(medianNow: number, median90d: number): number;
  web_avg_is_median(avg: number, volume48h: number): number;
  web_freshness(clock: number, stampMs: number, nowMs: number): number;
  web_bargain_holds(flip: boolean, seenAsk: number, ask: number, bid: number): number;
  web_order_unit_price(platinum: number, lot: number): number;
  web_order_lot_price(unit: number, lot: number): number;
  web_weekend_nudge(weekday: number): number;
  web_max_lot(bulk: number): number;
  web_listing_trades(quantity: number, bulk: number, unitPrice: number): number;
  web_riven_band(rerolls: number, hasUnrolled: number, hasRolled: number): number;
  web_session_budget_fits(budget: number, cap: number): number;
  web_clamp_session_budget(budget: number, cap: number): number;
}

let exports: WebExports | null = null;

export const MISSING_NATIVE = 'The view rules are a wasm32 build of rust/market-domain-web. Build it with `bun run build:web-domain` in frontend/ (Rust with the wasm32-unknown-unknown target).';

export function installNative(bytes: BufferSource): void {
  exports = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports as unknown as WebExports;
}

/** Compile off the main thread's synchronous path; main.ts awaits this. */
export async function startNative(bytes: BufferSource): Promise<void> {
  const { instance } = await WebAssembly.instantiate(bytes);
  exports = instance.exports as unknown as WebExports;
}

export function native(): WebExports {
  if (!exports) throw new Error(`View rules used before the module was instantiated. ${MISSING_NATIVE}`);
  return exports;
}

type ResultOf<Op extends WebRequest['op']> = Extract<WebResponse, { op: Op }>['result'];

/** Answer one object-shaped rule; throws the native error text. */
export function call<R extends WebRequest>(request: R): ResultOf<R['op']> {
  const wasm = native();
  const bytes = new TextEncoder().encode(JSON.stringify(request));
  const input = wasm.web_alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, input, bytes.length).set(bytes);
  const output = wasm.web_call(input, bytes.length);
  const length = wasm.web_result_len();
  // A fresh view: the call can grow memory and detach the old buffer.
  const text = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, output, length));
  wasm.web_free(input, bytes.length);
  wasm.web_free(output, length);
  const answer = JSON.parse(text) as { ok: WebResponse } | { error: string };
  if ('error' in answer) throw new Error(answer.error);
  return answer.ok.result as ResultOf<R['op']>;
}

/** A number as a native rule reads it (market_domain::js::JsNumber): what
 *  `Number(x)` gives, as a JS comparison or arithmetic on `x` would read it.
 *  JSON has no NaN or infinities, so those travel as their names. */
export function jsNumber(x: unknown): JsNumber {
  const n = Number(x);
  return Number.isFinite(n) ? n : (String(n) as Exclude<JsNumber, number>);
}
