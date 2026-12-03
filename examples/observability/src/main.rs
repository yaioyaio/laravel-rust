mod telemetry;

use std::error::Error;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;

use laravel::container::Container;
use laravel::http::server::{Handler, serve};
use laravel::log::Log;
use laravel::routing::Route;
use laravel::{Application, json};
use opentelemetry::logs::LoggerProvider;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;

use telemetry::{DEMO_MESSAGE, install_log_channel, trace_requests};

const APP_PORT: u16 = 18080;
const OTLP_PORT: u16 = 14318;

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut enabled = false;
    let mut port = APP_PORT;
    let mut otlp_port = OTLP_PORT;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--otel" => enabled = true,
            "--port" => port = parse_port(args.next())?,
            "--otlp-port" => otlp_port = parse_port(args.next())?,
            _ => return Err(
                "usage: laravel-observability-example [--otel] [--port PORT] [--otlp-port PORT]"
                    .into(),
            ),
        }
    }

    let endpoint = format!("http://127.0.0.1:{otlp_port}");
    let providers = enabled
        .then(|| telemetry::providers(&endpoint))
        .transpose()?;
    let handler = app_handler(Path::new(env!("CARGO_MANIFEST_DIR")), providers.as_ref())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let result = runtime.block_on(serve(
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        handler,
    ));
    runtime.shutdown_timeout(telemetry::EXPORT_TIMEOUT);

    if let Some((traces, logs)) = providers {
        let traces_result = traces.shutdown_with_timeout(telemetry::EXPORT_TIMEOUT);
        let logs_result = logs.shutdown_with_timeout(telemetry::EXPORT_TIMEOUT);
        if traces_result.is_err() || logs_result.is_err() {
            eprintln!("OpenTelemetry did not flush all pending records before shutdown");
        }
    }
    Ok(result?)
}

fn parse_port(arg: Option<String>) -> Result<u16, &'static str> {
    arg.and_then(|value| value.parse().ok())
        .filter(|port| *port != 0)
        .ok_or("port must be between 1 and 65535")
}

fn app_handler(
    base_path: &Path,
    providers: Option<&(SdkTracerProvider, SdkLoggerProvider)>,
) -> laravel::Result<Handler> {
    let app = Application::configure_detached(base_path)
        .with_routing(|routing| {
            routing.api(|| {
                Route::get("/items/{id}", || async {
                    #[cfg(test)]
                    tokio::task::yield_now().await;
                    Log::info(DEMO_MESSAGE);
                    "Item found\n"
                });
                #[cfg(test)]
                Route::get("/failure", || async {
                    fn fail() -> &'static str {
                        panic!("example handler failure")
                    }
                    fail()
                });
            });
        })
        .create();

    let container = app.container().clone();
    let _guard = Container::set_local_instance(container.clone());
    app.bootstrap();

    let config = app.config_repository();
    config.set("logging.default", "stderr");
    if let Some((_, logs)) = providers {
        install_log_channel(logs.logger("laravel-observability-example"));
        config.set(
            "logging.channels.example_otlp",
            json!({"driver": "example_otlp"}),
        );
        config.set(
            "logging.channels.example_stack",
            json!({"driver": "stack", "channels": ["stderr", "example_otlp"]}),
        );
        config.set("logging.default", "example_stack");
    }

    let handler = app.http_kernel()?.into_handler();
    let handler = match providers {
        Some((traces, _)) => trace_requests(handler, traces),
        None => handler,
    };
    Ok(Arc::new(move |request| {
        Box::pin(Container::scope(container.clone(), handler(request)))
    }))
}

#[cfg(test)]
mod tests;
