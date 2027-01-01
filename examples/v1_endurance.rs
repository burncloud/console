//! Offline v1.5 T10 receipt audit. This program never makes a request or authorizes release.
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, io::Read, process::ExitCode};

const HOUR: u64 = 3_600_000;
const N: usize = 500;
type Check<T> = Result<T, &'static str>;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Source {
    run: String,
    origin: String,
    region: String,
    client: String,
    overseas_client: bool,
    currency: String,
    router_build: String,
    node_build: String,
    node: String,
    gpu: String,
    model: String,
    weights_sha256: String,
    profile_sha256: String,
    price_version: String,
    account: String,
    provider: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    source: Source,
    evidence: String,
    synthetic: bool,
    locked_ms: u64,
    start_ms: u64,
    end_ms: u64,
    timeout_ms: u64,
    limit_ms: u64,
    first_limit_ms: u64,
    input_rate: u64,
    output_rate: u64,
    opening: u64,
    closing: u64,
    manual_repairs: u64,
    isolation_errors: u64,
    duplicate_payments: u64,
    samples: Vec<Sample>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    source: Source,
    mode: String,
    slot: usize,
    request: String,
    attempt: String,
    trace: String,
    start_ms: u64,
    elapsed_ms: u64,
    first_ms: Option<u64>,
    http: u16,
    finish: String,
    nonempty: bool,
    done: bool,
    injected: bool,
    gpu_receipt: Option<String>,
    fault: Option<Fault>,
    bill: Bill,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fault {
    reason: String,
    alert: String,
    acknowledged_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bill {
    entry: String,
    account: String,
    request: String,
    input: u64,
    output: u64,
    server_input: u64,
    server_output: u64,
    frozen: u64,
    charged: u64,
    released: u64,
    charges: u32,
}

fn tag(s: &str) -> bool {
    (1..=160).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}

fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) && s.bytes().any(|b| b != b'0')
}

impl Batch {
    fn validate(&self) -> Check<()> {
        let s = &self.source;
        if s.origin != "https://www.burncloud.com/v1"
            || s.provider != "burncloud_gpu"
            || !s.overseas_client
            || s.currency != "USD"
            || !digest(&s.weights_sha256)
            || !digest(&s.profile_sha256)
            || [
                &s.run,
                &s.region,
                &s.client,
                &s.router_build,
                &s.node_build,
                &s.node,
                &s.gpu,
                &s.model,
                &s.price_version,
                &s.account,
                &self.evidence,
            ]
            .iter()
            .any(|v| !tag(v))
        {
            return Err("missing source or unapproved origin/provider");
        }
        if self.samples.len() != 2 * N
            || self.locked_ms == 0
            || self.locked_ms >= self.start_ms
            || self.end_ms.checked_sub(self.start_ms) != Some(24 * HOUR)
            || !(1..=30_000).contains(&self.limit_ms)
            || !(1..=5_000).contains(&self.first_limit_ms)
            || self.first_limit_ms > self.limit_ms
            || self.timeout_ms < 30_000
            || self.input_rate == 0
            || self.output_rate == 0
        {
            return Err("invalid window, sample count, price or precommitted limits");
        }
        if self.manual_repairs != 0 || self.isolation_errors != 0 || self.duplicate_payments != 0 {
            return Err("manual repair, isolation error or duplicate payment");
        }
        Ok(())
    }
}

impl Sample {
    fn check(&self, p: &Batch, stream: bool) -> Check<()> {
        let b = &self.bill;
        if self.injected
            || self.source != p.source
            || b.account != p.source.account
            || b.request != self.request
            || self.elapsed_ms == 0
            || self
                .start_ms
                .checked_add(self.elapsed_ms)
                .is_none_or(|t| t > p.end_ms)
            || !(1..=N).contains(&self.slot)
        {
            return Err("mixed sources, owner mismatch, injected fault, invalid time or slot");
        }
        if b.charged.checked_add(b.released) != Some(b.frozen) {
            return Err("hold not fully reconciled");
        }
        if let Some(f) = &self.fault {
            if b.charged != 0
                || b.charges != 0
                || !tag(&f.reason)
                || !tag(&f.alert)
                || f.acknowledged_ms
                    .checked_sub(self.start_ms + self.elapsed_ms)
                    .is_none_or(|d| d > 300_000)
            {
                return Err("charged failure or missing/tardy alert");
            }
            return Ok(());
        }
        if self.http != 200
            || !self.nonempty
            || !matches!(self.finish.as_str(), "stop" | "length")
            || self.done != stream
            || self.first_ms.is_some() != stream
            || self.first_ms.is_some_and(|t| t == 0 || t > self.elapsed_ms)
            || self.elapsed_ms > p.timeout_ms
            || !self.gpu_receipt.as_deref().is_some_and(tag)
        {
            return Err("invalid delivery, completion, latency or GPU receipt");
        }
        if b.input == 0
            || !(1..=64).contains(&b.output)
            || b.input != b.server_input
            || b.output != b.server_output
            || b.charges != 1
            || b.charged == 0
            || (u128::from(b.input) * u128::from(p.input_rate))
                .checked_add(u128::from(b.output) * u128::from(p.output_rate))
                != Some(u128::from(b.charged) * 1_000_000)
        {
            return Err("unverified usage or incorrect charge");
        }
        Ok(())
    }
}

#[derive(Default)]
struct Group {
    hours: [usize; 24],
    elapsed: Vec<u64>,
    first: Vec<u64>,
    faults: Vec<Value>,
}

fn latency(times: &mut [u64]) -> (u64, u64) {
    times.sort_unstable();
    (
        times[(times.len() * 95).div_ceil(100) - 1],
        times[times.len() - 1],
    )
}

impl Group {
    fn record(&mut self, s: &Sample, hour: usize, stream: bool, timeout: u64) {
        self.hours[hour] += 1;
        let mut total = s.elapsed_ms;
        let mut first = s.first_ms.unwrap_or_default();
        if let Some(f) = &s.fault {
            total = total.max(timeout);
            first = first.max(timeout);
            self.faults.push(json!({"request":s.request,"trace":s.trace,
                "reason":f.reason,"alert":f.alert,"http":s.http,"elapsed_ms":s.elapsed_ms}));
        }
        self.elapsed.push(total);
        if stream {
            self.first.push(first);
        }
    }
    fn summary(&mut self, p: &Batch) -> Check<Value> {
        if self.elapsed.len() != N || self.hours.contains(&0) {
            return Err("missing group or hourly coverage");
        }
        let (p95, max) = latency(&mut self.elapsed);
        let first = (!self.first.is_empty()).then(|| latency(&mut self.first));
        let successes = N - self.faults.len();
        let meets = successes >= 495
            && p95 <= p.limit_ms
            && first.is_none_or(|(t, _)| t <= p.first_limit_ms);
        Ok(
            json!({"meets":meets,"attempted":N,"successes":successes,"success_basis_points":successes*10_000/N,
            "hourly":self.hours,"p95_ms":p95,"max_ms":max,"first_p95_ms":first.map(|v|v.0),
            "first_max_ms":first.map(|v|v.1),"failures":self.faults}),
        )
    }
}

fn audit(p: &mut Batch) -> Check<Value> {
    p.validate()?;
    p.samples.sort_unstable_by_key(|s| s.start_ms);
    let (mut normal, mut stream) = (Group::default(), Group::default());
    let mut slots = HashSet::new();
    let mut ids = HashSet::new();
    let mut wallet = p.opening;
    let mut end = p.start_ms;
    for s in &p.samples {
        let is_stream = match s.mode.as_str() {
            "json" => false,
            "sse" => true,
            _ => return Err("unknown mode"),
        };
        s.check(p, is_stream)?;
        if !slots.insert((is_stream, s.slot)) || s.start_ms < end {
            return Err("duplicate slot, concurrent sample or timestamp outside window");
        }
        end = s.start_ms + s.elapsed_ms;
        for (kind, value) in [
            Some(&s.request),
            Some(&s.attempt),
            Some(&s.trace),
            Some(&s.bill.entry),
            s.gpu_receipt.as_ref(),
        ]
        .into_iter()
        .enumerate()
        {
            if value.is_some_and(|v| !tag(v) || !ids.insert((kind, v))) {
                return Err("missing or duplicate evidence ID");
            }
        }
        if wallet < s.bill.frozen {
            return Err("insufficient prepayment");
        }
        wallet -= s.bill.charged;
        let hour = usize::try_from((s.start_ms - p.start_ms) / HOUR).map_err(|_| "invalid hour")?;
        let group = if is_stream { &mut stream } else { &mut normal };
        group.record(s, hour, is_stream, p.timeout_ms);
    }
    if wallet != p.closing {
        return Err("wallet mismatch");
    }
    let ordinary = normal.summary(p)?;
    let sse = stream.summary(p)?;
    Ok(
        json!({"run":p.source.run,"synthetic":p.synthetic,"release_authorized":false,
        "thresholds_met":ordinary["meets"]==true && sse["meets"]==true,
        "charged_nanos":p.opening-wallet,"json":ordinary,"sse":sse}),
    )
}

fn read() -> Check<Batch> {
    const MAX: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "input failure")?;
    if bytes.len() as u64 > MAX {
        return Err("input too large");
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid evidence schema")
}

fn main() -> ExitCode {
    match read().and_then(|mut p| audit(&mut p)) {
        Ok(report) => {
            println!("{report}");
            if report["thresholds_met"] == true && report["synthetic"] == false {
                return ExitCode::SUCCESS;
            }
        }
        Err(e) => eprintln!("T10: {e}"),
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> Batch {
        let source = json!({"run":"pilot-1","origin":"https://www.burncloud.com/v1","region":"us-west",
            "client":"external-1","overseas_client":true,"currency":"USD","router_build":"r1","node_build":"n1","node":"node-1","gpu":"gpu-1",
            "model":"pilot-model","weights_sha256":"a".repeat(64),"profile_sha256":"b".repeat(64),
            "price_version":"p1","account":"a","provider":"burncloud_gpu"});
        let samples: Vec<_> = (0..1000u64)
            .map(|i| {
                let sse = i % 2 == 1;
                let id = format!("request-{i}");
                json!({"source":source,"mode":if sse{"sse"}else{"json"},"slot":i/2+1,
                "request":id,"attempt":format!("try-{i}"),"trace":format!("trace-{i}"),
                "start_ms":HOUR+i*86_400,"elapsed_ms":3000,"first_ms":sse.then_some(1000),
                "http":200,"finish":"stop","nonempty":true,"done":sse,"injected":false,
                "gpu_receipt":format!("compute-{i}"),"fault":null,
                "bill":{"entry":format!("entry-{i}"),"account":"a","request":id,
                    "input":512,"output":64,"server_input":512,"server_output":64,
                    "frozen":64000,"charged":64000,"released":0,"charges":1}})
            })
            .collect();
        serde_json::from_value(
            json!({"source":source,"evidence":"index-1","synthetic":true,
            "locked_ms":1,"start_ms":HOUR,"end_ms":25*HOUR,"timeout_ms":60000,"limit_ms":30000,
            "first_limit_ms":5000,"opening":100000000,"closing":36000000,
            "input_rate":100000000,"output_rate":200000000,"manual_repairs":0,
            "isolation_errors":0,"duplicate_payments":0,"samples":samples}),
        )
        .unwrap()
    }

    fn fail(batch: &mut Batch, i: usize) {
        let s = &mut batch.samples[i];
        s.http = 503;
        s.nonempty = false;
        s.fault = Some(Fault {
            reason: "overload".into(),
            alert: format!("alert-{i}"),
            acknowledged_ms: s.start_ms + s.elapsed_ms + 5000,
        });
        batch.closing += s.bill.charged;
        s.bill.charged = 0;
        s.bill.released = s.bill.frozen;
        s.bill.charges = 0;
    }

    #[test]
    fn exact_thresholds_count_real_failures_and_never_authorize_release() {
        let mut p = synthetic();
        for i in 0..10 {
            fail(&mut p, i);
        }
        let report = audit(&mut p).unwrap();
        assert_eq!(report["thresholds_met"], true);
        assert_eq!(report["release_authorized"], false);
        assert_eq!(report["json"]["successes"], 495);
        assert_eq!(report["sse"]["first_max_ms"], 60000);
        fail(&mut p, 11);
        let report = audit(&mut p).unwrap();
        assert_eq!(report["thresholds_met"], false);
        assert_eq!(report["json"]["meets"], true);
        assert_eq!(report["sse"]["successes"], 494);
    }

    #[test]
    fn p95_is_rank_475_and_includes_failed_requests() {
        let mut p = synthetic();
        for s in &mut p.samples[..50] {
            s.elapsed_ms = 31000;
            if s.first_ms.is_some() {
                s.first_ms = Some(5001);
            }
        }
        assert_eq!(audit(&mut p).unwrap()["thresholds_met"], true);
        fail(&mut p, 50);
        fail(&mut p, 51);
        let report = audit(&mut p).unwrap();
        assert_eq!(report["json"]["p95_ms"], 31000);
        assert_eq!(report["sse"]["first_p95_ms"], 5001);
        assert_eq!(report["thresholds_met"], false);
    }

    #[test]
    fn reject_incomplete_cross_run_or_inconsistent_evidence() {
        let mut batch = synthetic();
        macro_rules! reject {
            ($field:expr,$value:expr) => {{
                let original = std::mem::replace(&mut $field, $value);
                assert!(audit(&mut batch).is_err(), stringify!($field));
                $field = original;
            }};
        }
        reject!(batch.end_ms, HOUR * 24);
        reject!(batch.samples[2].slot, 1);
        reject!(batch.samples[2].source.router_build, "r2".into());
        reject!(batch.samples[2].source.gpu, String::new());
        reject!(batch.samples[2].gpu_receipt, None);
        reject!(batch.samples[2].attempt, "try-1".into());
        reject!(batch.samples[2].bill.charges, 2);
        reject!(batch.samples[2].bill.charged, 63999);
        reject!(batch.samples[2].bill.server_output, 63);
        reject!(batch.samples[2].bill.account, "other".into());
        reject!(batch.samples[1].done, false);
        reject!(batch.samples[1].injected, true);
        reject!(batch.closing, 0);
        reject!(batch.duplicate_payments, 1);
        reject!(batch.isolation_errors, 1);
        reject!(batch.manual_repairs, 1);
        fail(&mut batch, 0);
        batch.samples[0].fault.as_mut().unwrap().alert.clear();
        assert!(audit(&mut batch).is_err());
        batch.samples.pop();
        assert!(audit(&mut batch).is_err());
    }

    #[test]
    fn reject_a_full_count_without_hourly_coverage() {
        let mut batch = synthetic();
        for s in &mut batch.samples {
            s.start_ms = batch.start_ms + (s.start_ms - batch.start_ms) / 2;
        }
        assert_eq!(
            audit(&mut batch).unwrap_err(),
            "missing group or hourly coverage"
        );
    }
}
