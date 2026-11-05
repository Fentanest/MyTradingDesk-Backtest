//! LS input adapter for the shared reimport reservation/proof/backup/WAL engine.
//! Transport remains ls-coordinator; no broker credentials or direct egress here.
use super::*;
use crate::candle_ingestion::ProviderProof;
use kis_pages::PageProof;

fn tr(c: &Coordinate) -> &'static str { if c.period == "1m" { "g3203" } else { "g3204" } }
fn midnight(date: &str) -> Result<i64> {
    let date = NaiveDate::parse_from_str(date, "%Y%m%d")?;
    use chrono::TimeZone;
    chrono_tz::America::New_York.from_local_datetime(&date.and_hms_opt(0,0,0).unwrap())
        .single().map(|v|v.timestamp()).context("ambiguous ET date")
}
pub(super) fn cursor(c: &Coordinate) -> Result<Cursor> {
    let mut cursor = Cursor::new("D", &c.start, &c.target)?;
    if c.period == "1m" {
        cursor.start = midnight(&c.start)?;
        let next = NaiveDate::parse_from_str(&c.target,"%Y%m%d")?.succ_opt().context("date overflow")?;
        cursor.end = midnight(&next.format("%Y%m%d").to_string())? - 1;
        cursor.unit = 60;
    }
    cursor.window_start = cursor.start;
    cursor.window_end = cursor.end;
    cursor.inner_end = cursor.end;
    Ok(cursor)
}
fn text(v: &Value, key: &str) -> String { v[key].as_str().unwrap_or("").trim().to_string() }
fn continuation(previous: Option<&Pending>) -> Result<(String,String,String)> {
    let Some(p) = previous else { return Ok(Default::default()); };
    // These public continuation fields were sealed with the raw page proof.
    let next = &p.page.request["next"];
    Ok((text(next,"date"),text(next,"aux"),p.provider.tr_cont_key.clone()))
}
fn request_body(c: &Coordinate, exchange: &str, previous: Option<&Pending>) -> Result<Value> {
    ensure!(matches!(exchange,"81"|"82"),"US exchange unavailable");
    let (date,aux,_) = continuation(previous)?;
    let start = if c.start == c.target { NaiveDate::parse_from_str(&c.start,"%Y%m%d")?.pred_opt().context("date underflow")?.format("%Y%m%d").to_string() } else { c.start.clone() };
    let mut body = json!({"delaygb":"R","keysymbol":format!("{exchange}{}",c.code),"exchcd":exchange,"symbol":c.code,
        "qrycnt":crate::ls_rest::OVERSEAS_CHART_PAGE_ROWS,"comp_yn":"N","sdate":start,"edate":c.target,"cts_date":date});
    if c.period == "1m" { body["ncnt"]=json!(1);body["cts_time"]=json!(aux); }
    else { body["sujung"]=json!("Y");body["gubun"]=json!("2");body["cts_info"]=json!(aux); }
    Ok(json!({format!("{}InBlock",tr(c)):body}))
}
pub(super) async fn request(ls: &crate::ls_rest::LsAuth, root: &Path, c: &Coordinate, _cursor: &Cursor, previous: Option<&Pending>) -> Result<(u16,Value)> {
    let exchange=crate::us_candle_store::exchcd_for_symbol(root.to_str().context("root encoding")?,&c.code).context("US symbol absent from canonical universe")?;
    let body=request_body(c,&exchange,previous)?;
    let (_,_,key)=continuation(previous)?;
    let page=crate::ls_rest::single_send_scope(ls.call_ingestion_page(tr(c),body.clone(),&key,previous.is_some())).await
        .map_err(|_|anyhow::anyhow!("LS page transport failed"))?;
    Ok((page.http_status,json!({"request":{"tr_id":tr(c),"body":body,"continuation_key":key},
        "raw_response":page.raw_response,"tr_cont":page.tr_cont,"tr_cont_key":page.tr_cont_key,
        "http_status":page.http_status,"response_at":page.response_at,"retries":page.retries})))
}
fn raw_labels(c:&Coordinate,payload:&Value)->Result<Vec<i64>> {
    payload[format!("{}OutBlock1",tr(c))].as_array().context("LS output block missing")?.iter().map(|row| {
        let date=row["date"].as_str().context("LS row date missing")?;
        if c.period=="1m" {
            let time=row["loctime"].as_str().context("LS row clock missing")?;
            let ts=crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date,time);
            ensure!(ts>0,"LS row timestamp invalid");Ok(ts)
        } else { Ok(NaiveDate::parse_from_str(date,"%Y%m%d")?.and_hms_opt(0,0,0).unwrap().and_utc().timestamp()) }
    }).collect()
}
pub(super) fn rows(c:&Coordinate,payload:&Value,cursor:&Cursor)->Result<Vec<crate::candle::Candle>> {
    let raw=raw_labels(c,payload)?;
    let mut parsed=if c.period=="1m" { crate::ls_rest::parse_g3203_candles(payload) } else { crate::ls_rest::parse_g3204_candles(payload) };
    ensure!(parsed.len()==raw.len(),"LS row parsing incomplete");
    if c.period=="1m" {crate::ls_overseas_chart::relabel_minute_bars_to_interval_start(&mut parsed,1);}
    let mut rows=crate::us_candle_store::settled_store_bars(&parsed,&c.period,chrono::Utc::now().timestamp());
    rows.retain(|r|r.ts>=cursor.start && r.ts<=cursor.end);
    Ok(rows)
}
// Replay reconstructs every public request and transition from sealed raw bytes.
fn decode(c:&Coordinate,before:&Cursor,envelope:&Value,previous:Option<&Pending>)->Result<Pending> {
    let req=&envelope["request"];
    let exchange=req["body"][format!("{}InBlock",tr(c))]["exchcd"].as_str().context("LS exchange missing")?;
    let (_,_,key)=continuation(previous)?;
    ensure!(*req==json!({"tr_id":tr(c),"body":request_body(c,exchange,previous)?,"continuation_key":key}),"LS request contract mismatch");
    let raw=envelope["raw_response"].as_str().context("LS raw missing")?;
    let payload:Value=serde_json::from_str(raw)?;
    ensure!(envelope["http_status"].as_u64()==Some(200),"LS HTTP response failed");
    let no_data=text(&payload,"rsp_cd")=="IGW40011";
    ensure!(no_data || crate::ls_rest::chart_response_success(&text(&payload,"rsp_cd")),"LS provider response failed");
    ensure!(no_data || payload[format!("{}OutBlock",tr(c))].is_object(),"LS header block missing");
    let labels=if no_data {vec![]} else {raw_labels(c,&payload)?};
    let block=&payload[format!("{}OutBlock",tr(c))];
    let date=text(block,"cts_date");let aux=text(block,if c.period=="1m" {"cts_time"}else{"cts_info"});
    let oldest=labels.iter().copied().min();
    let done=no_data || text(envelope,"tr_cont").eq_ignore_ascii_case("N") || crate::ls_rest::cursor_is_sentinel(&date)
        || oldest.is_some_and(|v|v<=before.start);
    let mut after=before.clone();
    if done { after.termination=Some(Termination::RangeComplete); }
    else {
        let prior=continuation(previous)?;
        ensure!(!date.is_empty() && (date.clone(),aux.clone())!=(prior.0,prior.1),"LS cursor made no progress");
        let oldest=oldest.context("LS empty page without termination")?;
        ensure!(oldest<=before.inner_end,"LS page made no progress");
        after.inner_end=oldest-before.unit;
    }
    let request=json!({"gateway_request":req,"next":{"date":date,"aux":aux}});
    let proof=ProviderProof { provider:"ls".into(),endpoint_tr:tr(c).into(),
        request_date_start:c.start.clone(),request_date_end:c.target.clone(),
        cursor_before:serde_json::to_string(before)?,cursor_after:serde_json::to_string(&after)?,
        tr_cont:text(envelope,"tr_cont"),tr_cont_key:text(envelope,"tr_cont_key"),
        expected_out_blocks:vec![format!("{}OutBlock",tr(c)),format!("{}OutBlock1",tr(c))],
        observed_out_blocks:if no_data {vec![]} else {vec![format!("{}OutBlock",tr(c)),format!("{}OutBlock1",tr(c))]},http_status:200,
        provider_code:text(&payload,"rsp_cd"),response_at:text(envelope,"response_at"),
        request_hash:sha(&serde_json::to_vec(&request)?),response_hash:sha(raw.as_bytes()),raw_response:raw.into(),..Default::default() };
    Ok(Pending { page:PageProof {request,response_hash:proof.response_hash.clone(),provider_document_id:String::new(),
        reason:if done {"range_complete"} else {"continuation"}.into(),cursor_before:before.clone(),cursor_after:after},provider:proof })
}
pub(super) fn prepare(run:&Path,c:&Coordinate,before:&Cursor,envelope:&Value,previous:Option<&Pending>)->Result<Pending> {
    let mut p=decode(c,before,envelope,previous)?;
    let id=crate::candle_ingestion::persist_provider_proof(run.to_str().context("run encoding")?,"kis-page",&mut p.provider)?;
    p.page.provider_document_id=id;
    Ok(p)
}
pub(super) fn validate_page(c:&Coordinate,p:&Pending,raw:&str,previous:Option<&Pending>)->Result<()> {
    // Raw bytes have already been hash-verified by the common engine. Rebuilt
    // provider metadata must be byte-identical apart from its persisted raw ref.
    let envelope=json!({"request":p.page.request["gateway_request"],"raw_response":raw,
        "http_status":p.provider.http_status,"tr_cont":p.provider.tr_cont,"tr_cont_key":p.provider.tr_cont_key,
        "response_at":p.provider.response_at});
    if let Some(prior)=previous { ensure!(p.page.request["gateway_request"]["body"][format!("{}InBlock",tr(c))]["exchcd"]==prior.page.request["gateway_request"]["body"][format!("{}InBlock",tr(c))]["exchcd"],"LS exchange changed within run"); }
    let mut rebuilt=decode(c,&p.page.cursor_before,&envelope,previous)?;
    ensure!(serde_json::to_value(&rebuilt.page.request)?==p.page.request && serde_json::to_value(&rebuilt.page.cursor_after)?==serde_json::to_value(&p.page.cursor_after)?,"LS page transition changed");
    rebuilt.provider.raw_response_ref=p.provider.raw_response_ref.clone();
    ensure!(serde_json::to_value(&rebuilt.provider)?==serde_json::to_value(&p.provider)?,"LS provider proof changed");
    Ok(())
}

pub(super) fn require_calendar(root:&Path,c:&Coordinate)->Result<()> {
    let target=NaiveDate::parse_from_str(&c.target,"%Y%m%d")?;
    operator::closed(c,chrono::Utc::now())?;
    let engine=crate::candle_expectations::ExpectationEngine::load(root,0)?;
    ensure!(matches!(engine.expected_periods("regular","regular","D",crate::candle_expectations::DateRange{
        start:target,end:target,as_of:chrono::Utc::now() })?,
        crate::candle_expectations::PeriodOutcome::Available{periods,..} if periods.iter().any(|p|p.state==crate::candle_expectations::PeriodState::Closed)),
        "US target is not a calendar-verified closed trading day");
    Ok(())
}
