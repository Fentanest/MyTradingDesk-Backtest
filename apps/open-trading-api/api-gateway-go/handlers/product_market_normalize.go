// Provider normalizers preserve market-data.v1 decimals and optional payloads.
//
// Track G4 conclusion: KIS bond prices/yields and Toss sovereign-yield values
// keep distinct BondMetrics and IndicatorMetrics meanings. Empty optional bond
// fields stay empty when the official selector does not provide them. Filling
// duration/convexity by inference or normalizing a KR_BOND_* indicator as a
// tradable bond security was rejected.
// N4-ETF preserves only ka40002/t1901 ETF tax strings from the existing
// response. Raw strings never use decimal/trim helpers or establish eligibility.
package handlers

import (
	"fmt"
	"strings"
	"time"

	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

func normalizeProductMarketPayload(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	return normalizeProductMarketPayloadAt(request, doc, time.Now().UTC())
}

func normalizeProductMarketPayloadAt(request ProductMarketDataRequest, doc map[string]any, receivedAt time.Time) (ProductMarketDataPayload, error) {
	payload, err := normalizeProductMarketFields(request, doc)
	if err != nil || request.Product != "etf" {
		return payload, err
	}
	selector := productMarketCapabilityMeasurements[request.Broker+"|"+request.Product+"|"+request.Operation].selector
	if request.Broker == "kiwoom" && request.Operation == "instrument_detail" && selector == "ka40002" {
		payload.Fund.TaxEvidence = portfoliomodel.PreserveRawTaxEvidence("kiwoom", selector, "etftxon_type", doc, receivedAt)
	}
	if request.Broker == "ls" && selector == "t1901" && (request.Operation == "snapshot" || request.Operation == "instrument_detail" || request.Operation == "nav") {
		row := asMap(doc["t1901OutBlock"])
		if payload.Fund == nil {
			// LS detail previously returned only Instrument; all three existing
			// t1901 operations carry the same selected fund evidence.
			payload.Fund = lsFundMetrics(row)
		}
		payload.Fund.TaxEvidence = portfoliomodel.PreserveRawTaxEvidence("ls", selector, "taxgubun", row, receivedAt)
	}
	return payload, nil
}

func normalizeProductMarketFields(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	switch request.Broker {
	case "kis":
		return normalizeKISProductMarket(request, doc)
	case "ls":
		return normalizeLSProductMarket(request, doc)
	case "kiwoom":
		return normalizeKiwoomProductMarket(request, doc)
	case "toss":
		return normalizeTossProductMarket(request, doc)
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("normalizer missing for broker %q", request.Broker)
	}
}

func normalizeKISProductMarket(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	if request.Product == "bond_security" {
		return normalizeKISBondSecurity(request, doc)
	}
	if isDomesticDerivativeProduct(request.Product) {
		return normalizeKISDomesticDerivative(request, doc)
	}
	if isOverseasDerivativeProduct(request.Product) {
		return normalizeKISOverseasDerivative(request, doc)
	}
	switch request.Operation {
	case "snapshot":
		row := firstMarketMap(doc["output"])
		return ProductMarketDataPayload{
			Snapshot: &NormalizedSnapshot{Currency: mapString(row, "crcd"), LastPrice: absoluteMarketDecimal(row["stck_prpr"]), Change: marketDecimal(row["prdy_vrss"]), ChangeRate: marketDecimal(row["prdy_ctrt"]), Volume: marketDecimal(row["acml_vol"]), PrevClose: absoluteMarketDecimal(row["stck_prdy_clpr"]), Open: absoluteMarketDecimal(row["stck_oprc"]), High: absoluteMarketDecimal(row["stck_hgpr"]), Low: absoluteMarketDecimal(row["stck_lwpr"])},
			Fund:     &NormalizedFundMetrics{NAV: marketDecimal(row["nav"]), PreviousNAV: marketDecimal(row["prdy_last_nav"]), TrackingError: marketDecimal(row["trc_errt"]), Disparity: marketDecimal(row["dprt"]), Leverage: marketDecimal(row["etf_trc_ert_mltp"])},
		}, nil
	case "instrument_detail":
		row := findMarketRow(doc["output"], request.Symbol, "shtn_pdno", "pdno", "std_pdno")
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{Name: mapString(row, "prdt_name"), EnglishName: mapString(row, "prdt_eng_name"), SecurityType: request.Product, Market: mapString(row, "mket_id_cd", "scty_grp_id_cd"), Currency: mapString(row, "tr_crcy_cd"), Status: mapString(row, "prdt_clsf_name"), ISIN: mapString(row, "std_pdno"), ListedDate: mapString(row, "lstg_dt", "stck_lstn_date"), MaturityDate: mapString(row, "mtrt_dt", "mtrt_date"), Issuer: mapString(row, "issu_istt_name")}}, nil
	case "nav":
		row := firstMarketMap(doc["output1"])
		return ProductMarketDataPayload{Fund: &NormalizedFundMetrics{NAV: marketDecimal(row["nav"]), PreviousNAV: marketDecimal(row["prdy_clpr_nav"]), TrackingError: marketDecimal(row["trc_errt"]), Disparity: marketDecimal(row["dprt"])}}, nil
	case "components":
		return ProductMarketDataPayload{Components: normalizeComponents(doc["output2"], "stck_shrn_iscd", "hts_kor_isnm", "etf_cnfg_issu_rlim", "stck_prpr")}, nil
	}
	return ProductMarketDataPayload{}, fmt.Errorf("KIS normalizer missing operation %q", request.Operation)
}

func normalizeLSProductMarket(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	selector := productMarketCapabilityMeasurements[request.Broker+"|"+request.Product+"|"+request.Operation].selector
	row := asMap(doc[selector+"OutBlock"])
	if isDomesticDerivativeProduct(request.Product) {
		return normalizeLSDomesticDerivative(request, selector, doc, row)
	}
	if isOverseasDerivativeProduct(request.Product) {
		return normalizeLSOverseasDerivative(request, selector, row)
	}
	switch request.Operation {
	case "snapshot":
		return ProductMarketDataPayload{Snapshot: &NormalizedSnapshot{Name: mapString(row, "hname"), Currency: "KRW", LastPrice: absoluteMarketDecimal(row["price"]), Change: marketDecimal(row["change"]), ChangeRate: marketDecimal(row["diff"]), Volume: marketDecimal(row["volume"]), Open: absoluteMarketDecimal(row["open"]), High: absoluteMarketDecimal(row["high"]), Low: absoluteMarketDecimal(row["low"])}, Fund: lsFundMetrics(row)}, nil
	case "instrument_detail":
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{Name: mapString(row, "hname"), SecurityType: request.Product, Currency: "KRW", ListedDate: mapString(row, "listdate"), MaturityDate: mapString(row, "lastdate"), Issuer: mapString(row, "opcom_nmk")}}, nil
	case "nav":
		return ProductMarketDataPayload{Fund: lsFundMetrics(row)}, nil
	case "components":
		return ProductMarketDataPayload{Components: normalizeComponents(doc["t1904OutBlock1"], "shcode", "hname", "weight", "price")}, nil
	case "orderbook":
		book := &NormalizedOrderbook{ObservedAt: mapString(row, "hotime")}
		for level := 1; level <= 10; level++ {
			book.Asks = append(book.Asks, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("offerho%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("offerrem%d", level)])})
			book.Bids = append(book.Bids, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("bidho%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("bidrem%d", level)])})
		}
		return ProductMarketDataPayload{Orderbook: book}, nil
	case "derivative_metrics":
		return ProductMarketDataPayload{Derivative: lsDerivativeMetrics(row)}, nil
	}
	return ProductMarketDataPayload{}, fmt.Errorf("LS normalizer missing operation %q", request.Operation)
}

func isDomesticDerivativeProduct(product string) bool {
	switch product {
	case "domestic_index_future", "domestic_index_option", "domestic_stock_future", "domestic_stock_option", "domestic_commodity_future":
		return true
	default:
		return false
	}
}

func isOverseasDerivativeProduct(product string) bool {
	return product == "overseas_future" || product == "overseas_option"
}

func normalizeKISDomesticDerivative(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	row := firstMarketMap(doc["output1"])
	if len(row) == 0 {
		row = firstMarketMap(doc["output"])
	}
	snapshot := &NormalizedSnapshot{
		Name: mapString(row, "hts_kor_isnm"), Currency: "KRW",
		LastPrice: absoluteMarketDecimal(row["futs_prpr"]), Change: marketDecimal(row["futs_prdy_vrss"]),
		ChangeRate: marketDecimal(row["futs_prdy_ctrt"]), Volume: marketDecimal(row["acml_vol"]),
		PrevClose: absoluteMarketDecimal(row["futs_prdy_clpr"]), Open: absoluteMarketDecimal(row["futs_oprc"]),
		High: absoluteMarketDecimal(row["futs_hgpr"]), Low: absoluteMarketDecimal(row["futs_lwpr"]),
		ObservedAt:   mapString(row, "stck_cntg_hour", "aspr_acpt_hour"),
		OpenInterest: marketDecimal(row["hts_otst_stpl_qty"]), SettlementPrice: absoluteMarketDecimal(row["sttl_price"]),
		Basis: marketDecimal(row["basis"]),
	}
	contract := &NormalizedDerivativeContract{
		Underlying: mapString(row, "bstp_cls_code"), ContractMonth: mapString(row, "futs_mtrt_date"),
		Expiry: mapString(row, "expr_date"), LastTrade: mapString(row, "futs_last_tr_date"),
		Strike: absoluteMarketDecimal(row["acpr"]), OptionType: mapString(row, "optn_kind_code"),
		Multiplier: marketDecimal(row["ctrt_size"]), TickSize: marketDecimal(row["tick_size"]), Exchange: "KRX",
	}
	switch request.Operation {
	case "snapshot":
		return ProductMarketDataPayload{Snapshot: snapshot, Contract: contract}, nil
	case "instrument_detail":
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{
			Name: snapshot.Name, SecurityType: request.Product, Market: "KRX", Currency: "KRW", MaturityDate: contract.Expiry,
		}, Contract: contract}, nil
	case "derivative_metrics":
		return ProductMarketDataPayload{Derivative: &NormalizedDerivativeMetrics{
			Underlying: contract.Underlying, StrikePrice: contract.Strike, OptionType: contract.OptionType,
			TheoreticalPrice: marketDecimal(row["hts_thpr"]), ImpliedVolatility: marketDecimal(row["hts_ints_vltl"]),
			Delta: marketDecimal(row["delta_val"]), Gamma: marketDecimal(row["gama"]), Vega: marketDecimal(row["vega"]),
			Theta: marketDecimal(row["theta"]), Rho: marketDecimal(row["rho"]), ExpiryDate: contract.Expiry,
		}, Contract: contract, Snapshot: snapshot}, nil
	case "orderbook":
		bookRow := firstMarketMap(doc["output2"])
		if len(bookRow) == 0 {
			bookRow = row
		}
		book := &NormalizedOrderbook{ObservedAt: mapString(bookRow, "aspr_acpt_hour")}
		for level := 1; level <= 5; level++ {
			book.Asks = append(book.Asks, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(bookRow[fmt.Sprintf("futs_askp%d", level)]), Volume: marketDecimal(bookRow[fmt.Sprintf("askp_rsqn%d", level)])})
			book.Bids = append(book.Bids, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(bookRow[fmt.Sprintf("futs_bidp%d", level)]), Volume: marketDecimal(bookRow[fmt.Sprintf("bidp_rsqn%d", level)])})
		}
		return ProductMarketDataPayload{Orderbook: book, Snapshot: snapshot}, nil
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("KIS domestic derivative normalizer missing operation %q", request.Operation)
	}
}

func normalizeLSDomesticDerivative(request ProductMarketDataRequest, selector string, doc, row map[string]any) (ProductMarketDataPayload, error) {
	contract := &NormalizedDerivativeContract{
		Underlying: mapString(row, "gmfutcode", "bcode"), ContractMonth: mapString(row, "futmonth"),
		Expiry: mapString(row, "lastmonth"), LastTrade: mapString(row, "lastmonth"),
		Strike: absoluteMarketDecimal(row["actprice"]), OptionType: mapString(row, "optcode", "callputgb"),
		Multiplier: marketDecimal(row["multiplier"]), TickSize: marketDecimal(row["ticksize"]), Exchange: "KRX",
	}
	snapshot := &NormalizedSnapshot{
		Name: mapString(row, "hname"), Currency: "KRW", LastPrice: absoluteMarketDecimal(row["price"]),
		Change: marketDecimal(row["change"]), ChangeRate: marketDecimal(row["diff"]), Volume: marketDecimal(row["volume"]),
		PrevClose: absoluteMarketDecimal(row["jnilclose"]), Open: absoluteMarketDecimal(row["open"]),
		High: absoluteMarketDecimal(row["high"]), Low: absoluteMarketDecimal(row["low"]), ObservedAt: mapString(row, "time", "hotime"),
		OpenInterest: marketDecimal(row["mgjv"]), SettlementPrice: absoluteMarketDecimal(row["recprice"]), Basis: marketDecimal(row["basis"]),
	}
	switch request.Operation {
	case "snapshot":
		return ProductMarketDataPayload{Snapshot: snapshot, Contract: contract}, nil
	case "orderbook":
		book := &NormalizedOrderbook{ObservedAt: mapString(row, "time", "hotime")}
		for level := 1; level <= 5; level++ {
			book.Asks = append(book.Asks, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("offerho%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("offerrem%d", level)])})
			book.Bids = append(book.Bids, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("bidho%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("bidrem%d", level)])})
		}
		return ProductMarketDataPayload{Orderbook: book, Snapshot: snapshot}, nil
	case "instrument_detail":
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{
			Name: snapshot.Name, SecurityType: request.Product, Market: "KRX", Currency: "KRW", MaturityDate: contract.Expiry,
		}, Contract: contract}, nil
	case "derivative_metrics":
		return ProductMarketDataPayload{Derivative: lsDerivativeMetrics(row), Contract: contract, Snapshot: snapshot}, nil
	case "investor_flow":
		if selector != "t2541" {
			return ProductMarketDataPayload{}, fmt.Errorf("LS investor selector %q is not commodity-futures t2541", selector)
		}
		return ProductMarketDataPayload{InvestorFlow: normalizeLSCommodityInvestor(row)}, nil
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("LS domestic derivative normalizer missing operation %q", request.Operation)
	}
}

func normalizeLSCommodityInvestor(row map[string]any) *NormalizedInvestorFlowPayload {
	participants := []struct {
		code  string
		label string
	}{
		{"08", "individual"}, {"17", "foreign"}, {"18", "institution_total"}, {"01", "securities"},
		{"03", "investment_trust"}, {"04", "bank"}, {"02", "insurance"}, {"05", "merchant_bank"},
		{"06", "pension_fund"}, {"07", "other"}, {"11", "state"}, {"00", "private_fund"},
	}
	rows := make([]NormalizedInvestorFlowRow, 0, len(participants))
	for _, participant := range participants {
		rows = append(rows, NormalizedInvestorFlowRow{
			Participant: participant.label, Buy: marketDecimal(row["ms_"+participant.code]),
			Sell: marketDecimal(row["md_"+participant.code]), Net: marketDecimal(row["svolume_"+participant.code]),
			Unit: "contracts", UpdatedAt: mapString(row, "cts_time"),
		})
	}
	return &NormalizedInvestorFlowPayload{Rows: rows}
}

func normalizeKISOverseasDerivative(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	row := firstMarketMap(doc["output"])
	if len(row) == 0 {
		row = firstMarketMap(doc["output1"])
	}
	contract := &NormalizedDerivativeContract{
		Expiry: mapString(row, "expr_date"), LastTrade: mapString(row, "trd_to_date"),
		Multiplier: marketDecimal(row["ctrt_size"]), TickSize: marketDecimalFields(row, "tick_sz", "tick_size"),
		Exchange: mapString(row, "exch_cd"),
	}
	snapshot := &NormalizedSnapshot{
		Currency: mapString(row, "crc_cd"), LastPrice: absoluteMarketDecimal(row["last_price"]),
		Change: marketDecimal(row["prev_diff_price"]), ChangeRate: marketDecimal(row["prev_diff_rate"]),
		Volume: marketDecimal(row["vol"]), PrevClose: absoluteMarketDecimal(row["prev_price"]),
		Open: absoluteMarketDecimal(row["open_price"]), High: absoluteMarketDecimal(row["high_price"]),
		Low:             absoluteMarketDecimalFields(row, "low_price", "lowp_rice"),
		ObservedAt:      mapString(row, "proc_date") + mapString(row, "proc_time"),
		SettlementPrice: absoluteMarketDecimal(row["sttl_price"]),
	}
	switch request.Operation {
	case "snapshot":
		return ProductMarketDataPayload{Snapshot: snapshot, Contract: contract}, nil
	case "orderbook":
		book := &NormalizedOrderbook{ObservedAt: mapString(row, "quot_date") + mapString(row, "quot_time")}
		levels := asArray(doc["output2"])
		if len(levels) == 0 {
			levels = []any{row}
		}
		for index, item := range levels {
			level := asMap(item)
			book.Asks = append(book.Asks, NormalizedOrderbookLevel{Level: index + 1, Price: absoluteMarketDecimal(level["ask_price"]), Volume: marketDecimal(level["ask_qntt"])})
			book.Bids = append(book.Bids, NormalizedOrderbookLevel{Level: index + 1, Price: absoluteMarketDecimal(level["bid_price"]), Volume: marketDecimal(level["bid_qntt"])})
		}
		return ProductMarketDataPayload{Orderbook: book, Snapshot: snapshot, Contract: contract}, nil
	case "instrument_detail":
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{
			SecurityType: request.Product, Market: contract.Exchange, Currency: snapshot.Currency,
			Status: mapString(row, "stat_tp"), ListedDate: mapString(row, "trd_fr_date"), MaturityDate: contract.Expiry,
		}, Contract: contract}, nil
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("KIS overseas derivative normalizer missing operation %q", request.Operation)
	}
}

func normalizeLSOverseasDerivative(request ProductMarketDataRequest, selector string, row map[string]any) (ProductMarketDataPayload, error) {
	if request.Product != "overseas_future" {
		return ProductMarketDataPayload{}, fmt.Errorf("LS selector %q does not prove overseas option support", selector)
	}
	contract := &NormalizedDerivativeContract{
		Underlying: mapString(row, "BscGdsCd"), ContractMonth: mapString(row, "LstngYr") + mapString(row, "LstngM"),
		Expiry: mapString(row, "MtrtDt"), LastTrade: mapString(row, "FnlDlDt"),
		Multiplier: marketDecimal(row["CtrtPrAmt"]), TickSize: marketDecimal(row["UntPrc"]), Exchange: mapString(row, "ExchCd"),
	}
	snapshot := &NormalizedSnapshot{
		Name: mapString(row, "SymbolNm", "symbolname"), Currency: mapString(row, "CrncyCd"),
		LastPrice: absoluteMarketDecimalFields(row, "TrdP", "price"), Change: marketDecimalFields(row, "YdiffP", "change"),
		ChangeRate: marketDecimalFields(row, "Diff", "diff"), Volume: marketDecimalFields(row, "TotQ", "volume"),
		PrevClose: absoluteMarketDecimalFields(row, "CloseP", "jnilclose"), Open: absoluteMarketDecimalFields(row, "OpenP", "open"),
		High: absoluteMarketDecimalFields(row, "HighP", "high"), Low: absoluteMarketDecimalFields(row, "LowP", "low"),
		ObservedAt:      mapString(row, "OvsDate") + mapString(row, "RcvTm", "hotime"),
		SettlementPrice: absoluteMarketDecimal(row["EcPrc"]),
	}
	switch request.Operation {
	case "snapshot":
		return ProductMarketDataPayload{Snapshot: snapshot, Contract: contract}, nil
	case "orderbook":
		book := &NormalizedOrderbook{ObservedAt: mapString(row, "hotime")}
		for level := 1; level <= 5; level++ {
			book.Asks = append(book.Asks, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("offerho%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("offerrem%d", level)])})
			book.Bids = append(book.Bids, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("bidho%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("bidrem%d", level)])})
		}
		return ProductMarketDataPayload{Orderbook: book, Snapshot: snapshot}, nil
	case "instrument_detail":
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{
			Name: snapshot.Name, SecurityType: request.Product, Market: contract.Exchange, Currency: snapshot.Currency,
			Status: mapString(row, "DlPsblCd"), ListedDate: mapString(row, "LstngDt"), MaturityDate: contract.Expiry,
		}, Contract: contract}, nil
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("LS overseas derivative normalizer missing operation %q", request.Operation)
	}
}

func normalizeKISBondSecurity(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	row := firstMarketMap(doc["output"])
	switch request.Operation {
	case "snapshot":
		yield := marketDecimal(row["ernn_rate"])
		yieldType := ""
		if yield != "" {
			yieldType = "current_yield"
		}
		return ProductMarketDataPayload{
			Snapshot: &NormalizedSnapshot{
				Name: mapString(row, "hts_kor_isnm"), Currency: "KRW",
				LastPrice: absoluteMarketDecimal(row["bond_prpr"]), Change: marketDecimal(row["bond_prdy_vrss"]),
				ChangeRate: marketDecimal(row["prdy_ctrt"]), Volume: marketDecimal(row["acml_vol"]),
				PrevClose: absoluteMarketDecimal(row["bond_prdy_clpr"]), Open: absoluteMarketDecimal(row["bond_oprc"]),
				High: absoluteMarketDecimal(row["bond_hgpr"]), Low: absoluteMarketDecimal(row["bond_lwpr"]),
			},
			Bond: &NormalizedBondMetrics{PriceType: "exchange_price", Yield: yield, YieldType: yieldType},
		}, nil
	case "orderbook":
		book := &NormalizedOrderbook{ObservedAt: mapString(row, "aspr_acpt_hour")}
		for level := 1; level <= 5; level++ {
			book.Asks = append(book.Asks, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("bond_askp%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("askp_rsqn%d", level)])})
			book.Bids = append(book.Bids, NormalizedOrderbookLevel{Level: level, Price: absoluteMarketDecimal(row[fmt.Sprintf("bond_bidp%d", level)]), Volume: marketDecimal(row[fmt.Sprintf("bidp_rsqn%d", level)])})
		}
		return ProductMarketDataPayload{Orderbook: book}, nil
	case "instrument_detail":
		currency := mapString(row, "tr_crcy_cd", "iso_crcy_cd")
		if currency == "" {
			currency = "KRW"
		}
		return ProductMarketDataPayload{Instrument: &NormalizedInstrument{
			Name: mapString(row, "prdt_name"), EnglishName: mapString(row, "prdt_eng_name"),
			SecurityType: request.Product, Market: "KRX", Currency: currency,
			Status: mapString(row, "bond_tr_stop_dvsn_cd"), ISIN: mapString(row, "pdno"),
			ListedDate: mapString(row, "lstg_dt"), MaturityDate: mapString(row, "expd_dt", "rdpt_dt"),
			Issuer: mapString(row, "issu_istt_name"),
		}}, nil
	case "bond_metrics":
		yield := marketDecimalFields(row, "bond_expd_asrc_erng_rt", "expd_asrc_erng_rt")
		yieldType := ""
		if yield != "" {
			yieldType = "maturity_guaranteed_rate"
		}
		return ProductMarketDataPayload{Bond: &NormalizedBondMetrics{
			Yield: yield, YieldType: yieldType,
			CouponRate:            marketDecimalFields(row, "ksd_rcvg_bond_srfc_inrt", "srfc_inrt"),
			FaceValue:             marketDecimal(row["papr"]),
			InterestPaymentMethod: mapString(row, "bond_int_dfrm_mthd_cd", "ksd_bond_int_dfrm_dvsn_cd"),
			RedemptionMethod:      mapString(row, "ksd_prca_rdpt_mthd_cd"),
		}}, nil
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("KIS bond-security normalizer missing operation %q", request.Operation)
	}
}

func normalizeKiwoomProductMarket(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	if request.Product == "etf" {
		switch request.Operation {
		case "snapshot":
			row := firstMarketMap(doc["etftisl_cntr_array"])
			return ProductMarketDataPayload{Snapshot: &NormalizedSnapshot{Name: mapString(doc, "stk_nm"), Currency: "KRW", LastPrice: absoluteMarketDecimal(row["cur_prc"]), Change: marketDecimal(row["pred_pre"]), Volume: absoluteMarketDecimal(row["trde_qty"]), ObservedAt: mapString(row, "cntr_tm")}, Fund: &NormalizedFundMetrics{IndexName: mapString(doc, "etfobjt_idex_nm"), IndexValue: absoluteMarketDecimal(doc["wonju_pric"])}}, nil
		case "instrument_detail":
			return ProductMarketDataPayload{Instrument: &NormalizedInstrument{Name: mapString(doc, "stk_nm"), SecurityType: "etf", Currency: "KRW"}, Fund: &NormalizedFundMetrics{IndexName: mapString(doc, "etfobjt_idex_nm")}}, nil
		case "nav":
			row := firstMarketMap(doc["etfnavarray"])
			return ProductMarketDataPayload{Fund: &NormalizedFundMetrics{NAV: marketDecimal(row["nav"]), TrackingError: marketDecimal(row["trace_eor_rt"]), Disparity: marketDecimal(row["dispty_rt"])}}, nil
		}
	}
	if request.Product == "elw" {
		switch request.Operation {
		case "snapshot":
			return ProductMarketDataPayload{Snapshot: &NormalizedSnapshot{Currency: "KRW", LastPrice: absoluteMarketDecimal(doc["cur_prc"]), Change: marketDecimal(doc["pred_pre"]), ChangeRate: marketDecimal(doc["flu_rt"])}}, nil
		case "instrument_detail":
			return ProductMarketDataPayload{Instrument: &NormalizedInstrument{SecurityType: "elw", Currency: "KRW", ListedDate: mapString(doc, "elwflo_dt"), MaturityDate: mapString(doc, "expr_dt"), Issuer: mapString(doc, "elwpblicte_orgn")}}, nil
		case "derivative_metrics":
			return ProductMarketDataPayload{Derivative: &NormalizedDerivativeMetrics{Underlying: mapString(doc, "bsis_aset_1"), StrikePrice: absoluteMarketDecimal(doc["elwexec_pric"]), OptionType: mapString(doc, "elwrght_type"), TheoreticalPrice: scaledMarketDecimal(doc["elwtheory_pric"], 2), ImpliedVolatility: marketDecimal(doc["iv"]), ConversionRate: marketDecimal(doc["elwcnvt_rt"]), ExpiryDate: mapString(doc, "expr_dt")}}, nil
		}
	}
	return ProductMarketDataPayload{}, fmt.Errorf("Kiwoom normalizer missing product operation %s/%s", request.Product, request.Operation)
}

func normalizeTossProductMarket(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	if request.Product == "bond_yield_indicator" {
		return normalizeTossBondYieldIndicator(request, doc)
	}
	row := findMarketRow(doc["result"], request.Symbol, "symbol")
	securityType := strings.ToUpper(mapString(row, "securityType"))
	accepted := map[string]map[string]bool{
		"etf":     {"ETF": true, "FOREIGN_ETF": true},
		"etn":     {"ETN": true},
		"warrant": {"STOCK_WARRANTS": true},
	}
	if !accepted[request.Product][securityType] {
		return ProductMarketDataPayload{}, fmt.Errorf("Toss securityType %q does not match requested product %q", securityType, request.Product)
	}
	return ProductMarketDataPayload{Instrument: &NormalizedInstrument{Name: mapString(row, "name"), EnglishName: mapString(row, "englishName"), SecurityType: strings.ToLower(securityType), Market: mapString(row, "market"), Currency: mapString(row, "currency"), Status: mapString(row, "status"), ISIN: mapString(row, "isinCode"), ListedDate: mapString(row, "listDate")}}, nil
}

func normalizeTossBondYieldIndicator(request ProductMarketDataRequest, doc map[string]any) (ProductMarketDataPayload, error) {
	symbol := strings.ToUpper(strings.TrimSpace(request.Symbol))
	tenor, ok := map[string]string{
		"KR_BOND_2Y": "2Y", "KR_BOND_3Y": "3Y", "KR_BOND_5Y": "5Y",
		"KR_BOND_10Y": "10Y", "KR_BOND_20Y": "20Y", "KR_BOND_30Y": "30Y",
	}[symbol]
	if !ok {
		return ProductMarketDataPayload{}, fmt.Errorf("unsupported Toss bond-yield indicator symbol %q", request.Symbol)
	}
	row := findMarketRow(doc["result"], symbol, "symbol")
	if !strings.EqualFold(mapString(row, "symbol"), symbol) {
		return ProductMarketDataPayload{}, fmt.Errorf("Toss bond-yield response omitted requested symbol %q", symbol)
	}
	value := marketDecimal(row["lastPrice"])
	indicator := &NormalizedIndicatorMetrics{Tenor: tenor, Unit: "percent", Value: value}
	switch request.Operation {
	case "snapshot":
		return ProductMarketDataPayload{
			Snapshot:  &NormalizedSnapshot{LastPrice: value, ObservedAt: mapString(row, "timestamp")},
			Indicator: indicator,
		}, nil
	case "indicator_metrics":
		return ProductMarketDataPayload{Indicator: indicator}, nil
	default:
		return ProductMarketDataPayload{}, fmt.Errorf("Toss bond-yield normalizer missing operation %q", request.Operation)
	}
}

func lsFundMetrics(row map[string]any) *NormalizedFundMetrics {
	return &NormalizedFundMetrics{NAV: marketDecimal(row["nav"]), PreviousNAV: marketDecimal(row["jnilnav"]), TrackingError: marketDecimal(row["trc_errt"]), Disparity: marketDecimal(row["dprt"]), Leverage: marketDecimal(row["leverage"]), IndexName: mapString(row, "upname"), IndexValue: marketDecimal(row["upprice"])}
}

func lsDerivativeMetrics(row map[string]any) *NormalizedDerivativeMetrics {
	return &NormalizedDerivativeMetrics{Underlying: mapString(row, "bcode", "hname2"), StrikePrice: absoluteMarketDecimal(row["elwexec"]), OptionType: mapString(row, "elwtype"), TheoreticalPrice: marketDecimal(row["theoryprice"]), ImpliedVolatility: marketDecimal(row["impv"]), Delta: marketDecimal(row["delt"]), Gamma: marketDecimal(row["gama"]), Vega: marketDecimal(row["vega"]), Theta: marketDecimal(row["ceta"]), Rho: marketDecimal(row["rhox"]), ConversionRate: marketDecimal(row["convrate"]), ExpiryDate: mapString(row, "lastdate")}
}

func normalizeComponents(value any, symbolKey, nameKey, weightKey, priceKey string) []NormalizedComponent {
	rows := asArray(value)
	components := make([]NormalizedComponent, 0, len(rows))
	for _, item := range rows {
		row := asMap(item)
		components = append(components, NormalizedComponent{Symbol: mapString(row, symbolKey), Name: mapString(row, nameKey), Weight: marketDecimal(row[weightKey]), Price: absoluteMarketDecimal(row[priceKey])})
	}
	return components
}

func firstMarketMap(value any) map[string]any {
	if row := asMap(value); row != nil {
		return row
	}
	for _, item := range asArray(value) {
		if row := asMap(item); row != nil {
			return row
		}
	}
	return map[string]any{}
}

func findMarketRow(value any, symbol string, keys ...string) map[string]any {
	if row := asMap(value); row != nil {
		return row
	}
	wanted := strings.TrimPrefix(strings.ToUpper(strings.TrimSpace(symbol)), "Q")
	var fallback map[string]any
	for _, item := range asArray(value) {
		row := asMap(item)
		if fallback == nil {
			fallback = row
		}
		for _, key := range keys {
			candidate := strings.TrimPrefix(strings.ToUpper(mapString(row, key)), "Q")
			if candidate == wanted {
				return row
			}
		}
	}
	if fallback != nil {
		return fallback
	}
	return map[string]any{}
}

func marketDecimal(value any) string {
	return strings.ReplaceAll(strings.TrimSpace(asString(value)), ",", "")
}

func marketDecimalFields(row map[string]any, keys ...string) string {
	for _, key := range keys {
		if value := marketDecimal(row[key]); value != "" {
			return value
		}
	}
	return ""
}

func absoluteMarketDecimal(value any) string {
	return strings.TrimLeft(marketDecimal(value), "+-")
}

func absoluteMarketDecimalFields(row map[string]any, keys ...string) string {
	return strings.TrimLeft(marketDecimalFields(row, keys...), "+-")
}

func scaledMarketDecimal(value any, places int) string {
	raw := marketDecimal(value)
	if raw == "" || strings.Contains(raw, ".") || places <= 0 {
		return raw
	}
	sign := ""
	if strings.HasPrefix(raw, "+") || strings.HasPrefix(raw, "-") {
		sign, raw = raw[:1], raw[1:]
	}
	for len(raw) <= places {
		raw = "0" + raw
	}
	return sign + raw[:len(raw)-places] + "." + raw[len(raw)-places:]
}
