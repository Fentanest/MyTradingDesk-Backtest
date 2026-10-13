import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { decodePortfolioPage, decodePortfolioProjection } from "./portfolio-contract";
const fixture = (name: string) => JSON.parse(readFileSync(new URL(`../../../../../../../tests/fixtures/n13-stage3/${name}`, import.meta.url), "utf8"));
test("N13 U8 actual Go page and HTTP projection preserve exact decimal/cash/weighted basis",()=>{
 const page=decodePortfolioPage(fixture("page-v3.json"));const projection=decodePortfolioProjection(fixture("projection-v2.json"));
 assert.equal(page.schema_version,3);assert.equal(page.holdings[0].broker_purchase_amount,"100.01");assert.equal(page.holdings[0].native?.purchase_amount.amount,"99.99");
 assert.equal(page.native_currency_totals?.[1].cash_amount.amount,"25");assert.equal(projection.holding_generation,page.holding_generation);
 assert.equal(projection.projections[0].native?.evaluation_amount.amount,"99.999");assert.equal(projection.projections[0].liquidation_cost?.amount,"0.02");
 assert.equal(projection.native_currency_totals?.[1].gross_return_pct.value_pct,"0.009000900090");assert.ok(projection.native_currency_totals?.[1].projected_after_cost_return_pct.value_pct?.startsWith("-"));
 assert.deepEqual(projection.account_valuations?.[0].native_currency_totals,projection.native_currency_totals);
});
test("N13 U8 old page2 and versionless projection keep new metrics unavailable",()=>{
 const page=fixture("page-v3.json");page.schema_version=2;
 for(const k of ["native_currency_totals","holding_generation","valuation_generation","performance_state"])delete page[k];
 for(const row of page.holdings)for(const k of ["native","quantity_decimal","average_price_decimal","broker_purchase_amount"])delete row[k];
 for(const row of page.valuations)delete row.native_currency_totals;
 const result=decodePortfolioPage(page);assert.equal(result.holdings[0].native?.purchase_amount.amount,null);assert.equal(result.native_currency_totals?.[1].cash_amount.amount,null);
 const projection=fixture("projection-v2.json");for(const k of ["schema_version","holding_generation","valuation_generation","native_currency_totals","account_valuations","venue_axis","valuation_basis","next_revaluation_at","recalc_identity"])delete projection[k];
 for(const r of projection.projections)for(const k of ["account_ref","broker","native","liquidation_cost","applied_venue","missing_venue","assumption_kind","missing_venue_reason","quoted_at","price_date","source","observed_at","axis","day_change_direction"])delete r[k];
 const old=decodePortfolioProjection(projection);assert.equal(old.projections[0].projected_after_cost_return_pct,null);assert.equal(old.projections[0].reason,"legacy_projection_unverified");
});
test("N13 U8 new mandatory fields, malformed metric and unexpected private fields fail closed",()=>{
 for(const k of ["native_currency_totals","holding_generation","valuation_generation","performance_state"]){const value=fixture("page-v3.json");delete value[k];assert.throws(()=>decodePortfolioPage(value));}
 for(const k of ["native_currency_totals","account_valuations","venue_axis","valuation_generation","valuation_basis","next_revaluation_at","recalc_identity"]){const value=fixture("projection-v2.json");delete value[k];assert.throws(()=>decodePortfolioProjection(value));}
 for(const mutation of [(v:ReturnType<typeof fixture>)=>{v.holdings[0].native.purchase_amount.amount="NaN";},(v:ReturnType<typeof fixture>)=>{v.holdings[0].native.purchase_amount.status="partial";},(v:ReturnType<typeof fixture>)=>{v.raw_account="secret-sentinel";},(v:ReturnType<typeof fixture>)=>{v.native_currency_totals[1].currency="EUR";}]){const value=fixture("page-v3.json");mutation(value);assert.throws(()=>decodePortfolioPage(value));}
});
