//! The log: to the Output panel, to a file, and to the terminal.

use std::fmt::Write as _;
use std::sync::Mutex;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, filter};
use vyron_core::log::{Level, LogBuffer};
use vyron_settings::Paths;

/// Sends the log to the Output panel.
struct OutputLayer(LogBuffer);

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name().starts_with("log.") {
            return; // Where a line of the `log` crate came from: noise here.
        }
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name().starts_with("log.") {
            return;
        }
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for OutputLayer {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut message = Message::default();
        event.record(&mut message);
        let level = match *event.metadata().level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            _ => Level::Debug,
        };
        self.0.push(level, event.metadata().target(), message.0);
    }
}

/// Starts the log. `VYRON_LOG` chooses what reaches the terminal and the
/// file (`info` by default); the Output panel shows VYRON's own lines, and
/// the errors of everything else.
pub fn init(buffer: &LogBuffer, paths: Option<&Paths>) {
    let terminal_filter =
        EnvFilter::try_from_env("VYRON_LOG").unwrap_or_else(|_| EnvFilter::new("warn,vyron=info"));
    let output = OutputLayer(buffer.clone()).with_filter(filter::filter_fn(|m| {
        // The panel speaks to people: VYRON's messages, and only the errors
        // of the libraries (their warnings go to the file).
        if m.target().starts_with("vyron") {
            *m.level() <= tracing::Level::INFO
        } else if m.target().starts_with("egui_winit::clipboard") {
            // A paste of a picture is tried as text first: the clipboard
            // answers that it holds no text, which is no fault.
            false
        } else {
            *m.level() <= tracing::Level::ERROR
        }
    }));
    let file = paths.and_then(|p| {
        std::fs::create_dir_all(&p.logs).ok()?;
        std::fs::File::create(p.logs.join("vyron.log")).ok()
    });
    let file_layer = file.map(|f| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(f))
            .with_filter(
                EnvFilter::try_from_env("VYRON_LOG")
                    .unwrap_or_else(|_| EnvFilter::new("warn,vyron=debug")),
            )
    });
    let terminal = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(terminal_filter);
    let _ = tracing_subscriber::registry()
        .with(output)
        .with(file_layer)
        .with(terminal)
        .try_init();
}
