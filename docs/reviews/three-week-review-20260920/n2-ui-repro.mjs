import { watchBotRuntimeBlockReasons } from "/tmp/mtd-review-20260920/candidate/apps/open-trading-api/strategy_builder/frontend/src/lib/watch-bot/runtime-events.ts";
const common = {kind:'dry-run',provider:'ls',market:'kr',marketSession:'',configuredProviders:['ls'],fillKind:'none'};
console.log(JSON.stringify(['bar_close','session_open','session_close','quote_tick'].map(t=>({trigger:t,reasons:watchBotRuntimeBlockReasons({...common,triggers:[t]})})),null,2));
