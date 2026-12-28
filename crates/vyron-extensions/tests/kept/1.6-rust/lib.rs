//! Built with the SDK of API 1.6, the day it was the last one.

use vyron_extension::{Context, Reply, service};

fn run(cx: Context) -> Reply {
    let answer = match cx.command.as_str() {
        "post" => service::post("milk", r#"{"add": 2}"#),
        _ => service::get("milk?shop=1"),
    };
    Reply::notify(match answer {
        Ok(answer) => format!("{} {}", answer.is_good(), answer.body),
        Err(why) => why,
    })
}

vyron_extension::extension_for!("1.6", run);
