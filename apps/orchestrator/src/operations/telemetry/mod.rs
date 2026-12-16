//! OpenTelemetry export (docs/adr/packaging.md#opentelemetry-export). Traces, metrics and logs are
//! pushed over OTLP/HTTP when the standard `OTEL_EXPORTER_OTLP_*` endpoint variables are set, and
//! metrics are also served for Prometheus when `CUBEBOT_METRICS_BIND_ADDR` is. Nothing is kept.
pub mod runs;

use axum::{Router, http::HeaderMap, routing::get};
use opentelemetry::{
    KeyValue, global,
    metrics::Histogram,
    propagation::Extractor,
    trace::{Link, SpanKind, TraceContextExt, TraceId, TracerProvider},
};
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, MetricExporter, SpanExporter};
use opentelemetry_sdk::{
    Resource,
    logs::SdkLoggerProvider,
    metrics::SdkMeterProvider,
    propagation::TraceContextPropagator,
    resource::{EnvResourceDetector, TelemetryResourceDetector},
    trace::{Sampler, SamplingResult, SdkTracerProvider, ShouldSample},
};
use prometheus::{Encoder, Registry, TextEncoder};
use std::{
    error::Error,
    net::SocketAddr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::{
    EnvFilter, Layer, filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt,
};

type Failure = Box<dyn Error + Send + Sync>;

const SCOPE: &str = "cubebot";
/// Seconds, as the HTTP conventions advise for `http.server.request.duration`.
const HTTP_BUCKETS: [f64; 14] = [
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];

static TRACED: AtomicBool = AtomicBool::new(false);
static MEASURED: AtomicBool = AtomicBool::new(false);

/// Flushes what is still queued when the process stops.
#[derive(Default)]
pub struct Telemetry {
    tracer: Option<SdkTracerProvider>,
    meter: Option<SdkMeterProvider>,
    logger: Option<SdkLoggerProvider>,
    registry: Option<Registry>,
}

fn set(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| !value.trim().is_empty())
}

/// A signal is pushed when an endpoint covers it and the standard switches leave it on.
fn pushed(signal: &str) -> bool {
    let off = std::env::var("OTEL_SDK_DISABLED").is_ok_and(|value| value == "true")
        || std::env::var(format!("OTEL_{signal}_EXPORTER")).is_ok_and(|value| value == "none");
    let endpoint =
        set("OTEL_EXPORTER_OTLP_ENDPOINT") || set(&format!("OTEL_EXPORTER_OTLP_{signal}_ENDPOINT"));
    endpoint && !off
}

/// The environment's resource attributes and service name win over the defaults.
fn resource() -> Resource {
    let builder = Resource::builder_empty()
        .with_service_name("cubebot-orchestrator")
        .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")))
        .with_detectors(&[
            Box::new(TelemetryResourceDetector),
            Box::new(EnvResourceDetector::new()),
        ]);
    match std::env::var("OTEL_SERVICE_NAME") {
        Ok(name) if !name.is_empty() => builder.with_service_name(name).build(),
        _ => builder.build(),
    }
}

/// The exporters' own HTTP client and SDK must not feed their activity back into the export.
fn own(metadata: &tracing::Metadata<'_>) -> bool {
    !["opentelemetry", "hyper", "reqwest", "h2", "rustls"]
        .iter()
        .any(|noisy| metadata.target().starts_with(noisy))
}

/// Polling loops are instrumented too and would be most of what is exported: a trace starts only
/// at a request or an agent run, and from there the operator's sampler decides.
#[derive(Clone, Debug)]
struct Roots(Sampler);

impl ShouldSample for Roots {
    fn should_sample(
        &self,
        parent: Option<&opentelemetry::Context>,
        trace: TraceId,
        name: &str,
        kind: &SpanKind,
        attributes: &[KeyValue],
        links: &[Link],
    ) -> SamplingResult {
        let wanted = *kind == SpanKind::Server || name.starts_with("invoke_agent");
        let sampler = if wanted { &self.0 } else { &Sampler::AlwaysOff };
        sampler.should_sample(parent, trace, name, kind, attributes, links)
    }
}

/// `OTEL_TRACES_SAMPLER` and its argument, for the traces `Roots` lets start.
fn sampler() -> Sampler {
    let ratio = std::env::var("OTEL_TRACES_SAMPLER_ARG")
        .ok()
        .and_then(|ratio| ratio.parse().ok())
        .unwrap_or(1.0);
    let chosen = match std::env::var("OTEL_TRACES_SAMPLER").as_deref() {
        Ok("always_off" | "parentbased_always_off") => Sampler::AlwaysOff,
        Ok("traceidratio" | "parentbased_traceidratio") => Sampler::TraceIdRatioBased(ratio),
        _ => Sampler::AlwaysOn,
    };
    // A caller's traceparent joins its trace, but anyone can send one: its sampled flag must
    // neither hide a request nor force one past the ratio.
    let roots = Roots(chosen);
    let sampler = Sampler::parent_based(roots.clone())
        .with_remote_parent_sampled(roots.clone())
        .with_remote_parent_not_sampled(roots);
    Sampler::ParentBased(Box::new(sampler))
}

fn meters(
    resource: &Resource,
    registry: Option<&Registry>,
) -> Result<Option<SdkMeterProvider>, Failure> {
    let push = pushed("METRICS");
    if !push && registry.is_none() {
        return Ok(None);
    }
    let mut builder = SdkMeterProvider::builder().with_resource(resource.clone());
    if push {
        builder = builder.with_periodic_exporter(MetricExporter::builder().with_http().build()?);
    }
    if let Some(registry) = registry {
        let reader = opentelemetry_prometheus::exporter()
            .with_registry(registry.clone())
            .build()?;
        builder = builder.with_reader(reader);
    }
    Ok(Some(builder.build()))
}

/// Installs the process's logging, and the exports the environment asks for. `filter` is
/// `RUST_LOG`, which bounds what is exported as much as what is printed.
pub fn init(filter: EnvFilter) -> Result<Telemetry, Failure> {
    if std::env::var("OTEL_EXPORTER_OTLP_PROTOCOL").is_ok_and(|protocol| protocol == "grpc") {
        return Err("OTEL_EXPORTER_OTLP_PROTOCOL=grpc is not supported: point the endpoint at the collector's OTLP/HTTP port (4318) and use http/protobuf".into());
    }
    // The exporters' HTTP client takes the process's TLS provider, which nothing else has set.
    let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
    let resource = resource();
    let tracer = match pushed("TRACES") {
        true => Some(
            SdkTracerProvider::builder()
                .with_resource(resource.clone())
                .with_sampler(sampler())
                .with_batch_exporter(SpanExporter::builder().with_http().build()?)
                .build(),
        ),
        false => None,
    };
    let logger = match pushed("LOGS") {
        true => Some(
            SdkLoggerProvider::builder()
                .with_resource(resource.clone())
                .with_batch_exporter(LogExporter::builder().with_http().build()?)
                .build(),
        ),
        false => None,
    };
    let registry = set("CUBEBOT_METRICS_BIND_ADDR").then(Registry::new);
    let meter = meters(&resource, registry.as_ref())?;
    let spans = tracer.as_ref().map(|provider| {
        tracing_opentelemetry::layer()
            .with_tracer(provider.tracer(SCOPE))
            .with_filter(filter_fn(own))
    });
    let logs = logger
        .as_ref()
        .map(|provider| OpenTelemetryTracingBridge::new(provider).with_filter(filter_fn(own)));
    // try_init also routes the `log` crate's records here, which libraries such as rustls use.
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().json())
        .with(spans)
        .with(logs)
        .try_init()?;
    if let Some(provider) = &tracer {
        global::set_tracer_provider(provider.clone());
        global::set_text_map_propagator(TraceContextPropagator::new());
        TRACED.store(true, Ordering::Relaxed);
    }
    if let Some(provider) = &meter {
        global::set_meter_provider(provider.clone());
        MEASURED.store(true, Ordering::Relaxed);
    }
    Ok(Telemetry {
        tracer,
        meter,
        logger,
        registry,
    })
}

impl Telemetry {
    /// Serves the Prometheus text format on its own plain listener, apart from the API.
    pub async fn serve_metrics(&self) -> Result<(), Failure> {
        let (Some(registry), Ok(address)) = (
            self.registry.clone(),
            std::env::var("CUBEBOT_METRICS_BIND_ADDR"),
        ) else {
            return Ok(());
        };
        let listener = tokio::net::TcpListener::bind(address.parse::<SocketAddr>()?).await?;
        tracing::info!(address = %listener.local_addr()?, "metrics listener ready");
        let scrape = move || {
            let registry = registry.clone();
            async move {
                let mut text = Vec::new();
                match TextEncoder::new().encode(&registry.gather(), &mut text) {
                    Ok(()) => Ok(([("content-type", prometheus::TEXT_FORMAT)], text)),
                    Err(_) => Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR),
                }
            }
        };
        let router = Router::new().route("/metrics", get(scrape));
        tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "metrics listener stopped");
            }
        });
        Ok(())
    }

    /// Blocks while the last batches leave, so it runs off the async workers.
    pub async fn shutdown(self) {
        let flushed = tokio::task::spawn_blocking(move || {
            let limit = Duration::from_secs(5);
            if let Some(provider) = self.tracer {
                let _ = provider.shutdown_with_timeout(limit);
            }
            if let Some(provider) = self.logger {
                let _ = provider.shutdown_with_timeout(limit);
            }
            if let Some(provider) = self.meter {
                let _ = provider.shutdown_with_timeout(limit);
            }
        });
        let _ = flushed.await;
    }
}

struct Headers<'a>(&'a HeaderMap);

impl Extractor for Headers<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|value| value.to_str().ok())
    }
    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(|name| name.as_str()).collect()
    }
}

/// Joins the caller's trace when the request carries a W3C `traceparent`.
pub fn continue_trace(span: &tracing::Span, headers: &HeaderMap) {
    if !TRACED.load(Ordering::Relaxed) {
        return;
    }
    let parent =
        global::get_text_map_propagator(|propagator| propagator.extract(&Headers(headers)));
    if parent.span().span_context().is_valid() {
        let _ = span.set_parent(parent);
    }
}

/// `http.server.request.duration`, by method, route template and status.
pub fn http_served(method: &str, route: &str, status: u16, took: Duration) {
    if !MEASURED.load(Ordering::Relaxed) {
        return;
    }
    static DURATION: OnceLock<Histogram<f64>> = OnceLock::new();
    let duration = DURATION.get_or_init(|| {
        global::meter(SCOPE)
            .f64_histogram("http.server.request.duration")
            .with_unit("s")
            .with_description("Duration of HTTP server requests.")
            .with_boundaries(HTTP_BUCKETS.to_vec())
            .build()
    });
    let mut attributes = vec![
        KeyValue::new("http.request.method", method.to_owned()),
        KeyValue::new("http.route", route.to_owned()),
        KeyValue::new("http.response.status_code", i64::from(status)),
    ];
    if status >= 500 {
        attributes.push(KeyValue::new("error.type", status.to_string()));
    }
    duration.record(took.as_secs_f64(), &attributes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry_sdk::trace::SamplingDecision;

    #[test]
    fn a_trace_starts_only_at_a_request_or_an_agent_run() {
        let sampled = |name: &str, kind: SpanKind| {
            let trace = TraceId::from_bytes([7; 16]);
            let result = Roots(Sampler::AlwaysOn).should_sample(None, trace, name, &kind, &[], &[]);
            result.decision == SamplingDecision::RecordAndSample
        };
        assert!(sampled("GET /api/agents", SpanKind::Server));
        assert!(sampled("invoke_agent Ada", SpanKind::Internal));
        assert!(!sampled("recover_interrupted", SpanKind::Internal));
    }

    #[test]
    fn a_callers_sampled_flag_neither_hides_nor_forces_a_request() {
        use opentelemetry::trace::{SpanContext, SpanId, TraceFlags, TraceState};
        let decided = |flags: TraceFlags, sampler: Sampler| {
            let trace = TraceId::from_bytes([7; 16]);
            let span = SpanId::from_bytes([1; 8]);
            let caller = SpanContext::new(trace, span, flags, true, TraceState::default());
            let parent = opentelemetry::Context::new().with_remote_span_context(caller);
            let roots = Roots(sampler);
            let sampler = Sampler::parent_based(roots.clone())
                .with_remote_parent_sampled(roots.clone())
                .with_remote_parent_not_sampled(roots);
            let name = "GET /api/agents";
            sampler
                .should_sample(Some(&parent), trace, name, &SpanKind::Server, &[], &[])
                .decision
        };
        let kept = SamplingDecision::RecordAndSample;
        assert_eq!(decided(TraceFlags::default(), Sampler::AlwaysOn), kept);
        assert_ne!(decided(TraceFlags::SAMPLED, Sampler::AlwaysOff), kept);
    }
}
