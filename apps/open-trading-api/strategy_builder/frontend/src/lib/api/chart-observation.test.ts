import assert from "node:assert/strict";
import test from "node:test";

import type { OverseasDeskChart } from "./overseas-market";
import { decodeChartObservation } from "./chart-observation";

const chart = {
 symbol:"AAPL", period:"1m", requestGeneration:"request-2", authority:{state:"open"},
 apiObservation:{contract:"uc2_api_observation_v1",request_generation:2,api_authority_before:1200,completed_at:1215,provider_as_of:null,provider_as_of_reason:"provider_asof_unknown",sessions:[]},
 windows:[{session:"premarket",tradingDate:"2026-09-09",sessionStartTs:600,endTs:1800}],
} as unknown as OverseasDeskChart;

test("UC2 decoder refuses false completion and retains all four session observations",()=>{
 const session={session:"premarket",trading_date:"2026-09-09",window_start:600,window_end:1200,first_trade_ts:660,reached_start:660,reached_end:1200,pagination_complete:true,session_start_reached:true,supply_policy_clear:true,parsing_ok:true,complete:true,reason:"api_observed",api_authority_before:1200,request_generation:2,provider_as_of:null,provider_as_of_reason:"provider_asof_unknown",completed_at:1215,observed_one_minute_count:2,verified_no_trade_count:0};
 const raw={...chart.apiObservation,sessions:["daytime","premarket","regular","after"].map(s=>({...session,session:s}))};
 assert.equal(decodeChartObservation(raw)?.sessions.length,4);
 assert.equal(decodeChartObservation({...raw,sessions:[{...session,parsing_ok:false}]}),null);
 assert.equal(decodeChartObservation({...raw,sessions:[{...session,verified_no_trade_count:1}]}),null);
});
