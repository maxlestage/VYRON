//! The messages of a session, as the protocol gives them in its examples
//! and its schema (version 1).

use std::path::PathBuf;
use vyron_acp::json;
use vyron_acp::session::{
    Agent, Kind, Permission, Server, Session, SignIn, Status, Stop, Tool, Update, authenticate,
    cancel, cancelled, initialize, method, new_session, prompt, spoken, update,
};

fn tell(details: vyron_acp::Value) -> Update {
    let (session, told) = update(&json!({ "sessionId": "s", "update": details })).unwrap();
    assert_eq!(session, "s");
    told
}

/// What VYRON says, word for word: the agents know no other.
#[test]
fn what_vyron_says_is_what_the_protocol_gives() {
    let hello = initialize();
    assert_eq!(hello["protocolVersion"], 1);
    // Neither files nor terminals: the agent would work in the project.
    assert_eq!(hello["clientCapabilities"], json!({}));
    let expected = json!({ "cwd": "/p", "mcpServers": [] });
    assert_eq!(new_session("/p", &[]), expected);
    // One that gives it tools: no kind is said of a program.
    let server = Server {
        name: "vyron".into(),
        program: "/opt/vyron".into(),
        args: vec!["--project-server".into(), "/copies/lent.json".into()],
        variables: vec![("A".into(), "1".into())],
    };
    let expected = json!([{
        "name": "vyron",
        "command": "/opt/vyron",
        "args": ["--project-server", "/copies/lent.json"],
        "env": [{ "name": "A", "value": "1" }],
    }]);
    assert_eq!(new_session("/p", &[server])["mcpServers"], expected);
    let text = json!({ "type": "text", "text": "t" });
    let expected = json!({ "sessionId": "s", "prompt": [text] });
    assert_eq!(prompt("s", "t"), expected);
    assert_eq!(cancel("s"), json!({ "sessionId": "s" }));
    assert_eq!(
        cancelled(),
        json!({ "outcome": { "outcome": "cancelled" } })
    );
    let methods = [
        method::INITIALIZE,
        method::NEW_SESSION,
        method::PROMPT,
        method::CANCEL,
        method::UPDATE,
        method::PERMISSION,
    ];
    let expected = [
        "initialize",
        "session/new",
        "session/prompt",
        "session/cancel",
        "session/update",
        "session/request_permission",
    ];
    assert_eq!(methods, expected);
}

#[test]
fn an_agent_presents_itself() {
    let agent = Agent::read(&json!({
        "protocolVersion": 1,
        "agentInfo": { "name": "nora-agent", "title": "Agent of Nora", "version": "1.0.0" },
        "authMethods": [{ "id": "login", "name": "Log in" }, { "id": "broken" }],
    }))
    .unwrap();
    assert_eq!(agent.version, 1);
    assert_eq!(agent.name.as_deref(), Some("Agent of Nora"));
    let login = SignIn {
        id: "login".into(),
        name: "Log in".into(),
        about: None,
    };
    assert_eq!(agent.sign_in, [login]);
    // Only the version is required; without it, it is no answer.
    let bare = Agent::read(&json!({ "protocolVersion": 2 })).unwrap();
    assert_eq!((bare.version, bare.name), (2, None));
    assert_eq!(Agent::read(&json!({})), None);
}

#[test]
fn ways_and_modes_keep_what_they_say() {
    let agent = Agent::read(&json!({
        "protocolVersion": 1,
        "authMethods": [
            { "id": "web", "name": "With a browser", "description": "Opens a page" },
            { "id": "key", "name": "With a key", "type": "agent", "description": " " },
            // VYRON did not say it knows this kind: it may not ask for it.
            { "id": "term", "name": "In a terminal", "type": "terminal" },
            { "id": "odd", "name": "Odd", "type": 3 },
            { "id": "blank", "name": " " },
            { "name": "Without an id" },
        ],
    }))
    .unwrap();
    let ways: Vec<_> = (agent.sign_in.iter())
        .map(|w| (w.id.as_str(), w.name.as_str(), w.about.as_deref()))
        .collect();
    let web = ("web", "With a browser", Some("Opens a page"));
    assert_eq!(ways, [web, ("key", "With a key", None)]);
    assert_eq!(method::AUTHENTICATE, "authenticate");
    assert_eq!(authenticate("web"), json!({ "methodId": "web" }));

    let long = "n".repeat(1_000);
    for session in [
        json!({ "sessionId": "s", "modes": { "currentModeId": "ask", "availableModes": [
            { "id": "ask", "name": "Ask first", "description": "Asks before it acts" },
            { "id": "free", "description": long },
        ] } }),
        json!({ "sessionId": "s", "configOptions": [
            { "id": "how", "category": "mode", "currentValue": "ask", "options": [
                { "group": "safe", "options": [
                    { "value": "ask", "name": "Ask first", "description": "Asks before it acts" },
                ] },
                { "value": "free", "description": long },
            ] },
        ] }),
    ] {
        let modes = Session::read(&session).unwrap().modes.unwrap().all;
        assert_eq!(modes[0].about.as_deref(), Some("Asks before it acts"));
        assert_eq!(
            (modes[1].id.as_str(), modes[1].name.as_str()),
            ("free", "free")
        );
        assert!(modes[1].about.as_ref().unwrap().chars().count() <= 301);
    }
}

#[test]
fn a_refused_version_says_the_ones_spoken() {
    let of = |detail: &str| spoken(detail);
    assert_eq!(of(r#"{"requested":1,"supported":[2,3]}"#), Some(3));
    // It speaks the one asked for: what is wrong is something else.
    assert_eq!(of(r#"{"requested":1,"supported":[1,2]}"#), None);
    for unread in [
        "",
        "not JSON",
        "{}",
        r#"{"supported":[]}"#,
        r#"{"supported":"2"}"#,
        r#"{"supported":[2,"3"]}"#,
        "[2]",
    ] {
        assert_eq!(of(unread), None, "{unread}");
    }
}

#[test]
fn a_mode_of_the_older_kind_is_set() {
    let session = Session::read(&json!({
        "sessionId": "s",
        "modes": { "currentModeId": "code", "availableModes": [
            { "id": "code", "name": "Code" }, { "id": "ask", "name": "Ask first" },
        ] },
    }))
    .unwrap();
    let modes = session.modes.as_ref().unwrap();
    assert_eq!(modes.current, "code");
    assert_eq!(modes.all[1].name, "Ask first");
    let (method, params) = session.set_mode("ask").unwrap();
    assert_eq!(method, "session/set_mode");
    assert_eq!(params, json!({ "sessionId": "s", "modeId": "ask" }));
    assert!(session.is_set("ask", &json!({})));
    // One it does not have is not asked for.
    assert_eq!(session.set_mode("plan"), None);
}

#[test]
fn a_mode_among_the_options_is_set_only_once_it_shows() {
    let options = |mode: &str| {
        json!([
            { "id": "model", "name": "Model", "category": "model", "type": "select",
              "currentValue": "ask", "options": [{ "value": "ask", "name": "Ask" }] },
            { "id": "how", "name": "Mode", "category": "mode", "type": "select",
              "currentValue": mode, "options": [
                { "group": "safe", "name": "Safe", "options": [{ "value": "ask", "name": "Ask" }] },
                { "value": "free", "name": "Free" },
            ] },
        ])
    };
    let session = Session::read(&json!({
        "sessionId": "s",
        "configOptions": options("free"),
        // The options win over the older modes.
        "modes": { "currentModeId": "ask", "availableModes": [] },
    }))
    .unwrap();
    assert_eq!(session.modes.as_ref().unwrap().current, "free");
    let (method, params) = session.set_mode("ask").unwrap();
    assert_eq!(method, "session/set_config_option");
    let expected = json!({ "sessionId": "s", "configId": "how", "value": "ask" });
    assert_eq!(params, expected);
    assert!(session.is_set("ask", &json!({ "configOptions": options("ask") })));
    // The same value in another option says nothing of this one.
    let mut other = options("ask");
    other[1]["id"] = json!("another");
    assert!(!session.is_set("ask", &json!({ "configOptions": other })));
    // The agent answered, and is still in the other mode.
    assert!(!session.is_set("ask", &json!({ "configOptions": options("free") })));
    assert!(!session.is_set("ask", &json!({})));
    // It says so too when it changes by itself.
    let changed =
        tell(json!({ "sessionUpdate": "config_option_update", "configOptions": options("free") }));
    assert_eq!(changed, Update::Mode("free".into()));
    let changed = tell(json!({ "sessionUpdate": "current_mode_update", "currentModeId": "free" }));
    assert_eq!(changed, Update::Mode("free".into()));
}

#[test]
fn a_session_without_modes_can_set_none() {
    let session = Session::read(&json!({ "sessionId": "s", "modes": null })).unwrap();
    assert_eq!(session.modes, None);
    assert_eq!(session.set_mode("ask"), None);
    assert!(!session.is_set("ask", &json!({})));
    assert_eq!(Session::read(&json!({})), None);
}

#[test]
fn a_tool_is_told_bit_by_bit() {
    let Update::Tool(mut tool) = tell(json!({
        "sessionUpdate": "tool_call", "toolCallId": "t", "title": "Edit main.rs",
        "kind": "edit", "status": "pending", "locations": [{ "path": "/p/main.rs", "line": 3 }],
    })) else {
        panic!("not a tool");
    };
    assert_eq!(tool.kind, Some(Kind::Edit));
    assert_eq!(tool.status, Some(Status::Pending));
    assert_eq!(tool.paths(), [PathBuf::from("/p/main.rs")]);
    let Update::Tool(more) = tell(json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed",
        "title": null, "content": [
            { "type": "content", "content": { "type": "text", "text": "Done." } },
            { "type": "diff", "path": "/p/main.rs", "oldText": "a", "newText": "b" },
            { "type": "diff", "path": "/p/lib.rs", "oldText": null, "newText": "c" },
            { "type": "terminal", "terminalId": "x" },
        ],
    })) else {
        panic!("not a tool");
    };
    tool.take(*more);
    // What is not said again stays.
    assert_eq!(tool.title.as_deref(), Some("Edit main.rs"));
    assert_eq!(tool.kind, Some(Kind::Edit));
    assert_eq!(tool.status, Some(Status::Done));
    assert_eq!(tool.detail.as_deref(), Some("Done."));
    let paths = [PathBuf::from("/p/main.rs"), PathBuf::from("/p/lib.rs")];
    assert_eq!(tool.paths(), paths);
    // A command stays in sight when what follows does not say it again.
    let mut run = Tool::read(&json!({
        "toolCallId": "r", "kind": "execute", "rawInput": { "command": "rm -r x" },
    }))
    .unwrap();
    let next = json!({ "toolCallId": "r", "status": "failed", "locations": [{ "path": "/p/x" }] });
    run.take(Tool::read(&next).unwrap());
    assert_eq!(run.kind, Some(Kind::Execute));
    assert_eq!(run.status, Some(Status::Failed));
    assert_eq!(run.input, Some(json!({ "command": "rm -r x" })));
    assert_eq!(run.paths(), [PathBuf::from("/p/x")]);
    // A kind of a later version is another kind, not an error.
    let new = Tool::read(&json!({ "toolCallId": "u", "kind": "dream", "status": "lost" })).unwrap();
    assert_eq!((new.kind, new.status), (Some(Kind::Other), None));
}

#[test]
fn what_a_tool_says_has_a_limit_and_its_files_have_none() {
    let long = "é".repeat(20_000);
    let places: Vec<_> = (0..50_000)
        .map(|i| json!({ "path": format!("/p/{}", i / 2) }))
        .collect();
    let tool = Tool::read(&json!({
        "toolCallId": "t", "title": long, "locations": places,
        "content": [{ "type": "content", "content": { "type": "text", "text": long } }],
    }))
    .unwrap();
    assert_eq!(tool.title.as_ref().unwrap().chars().count(), 301);
    assert_eq!(tool.detail.as_ref().unwrap().chars().count(), 10_001);
    // Each once, in their order, and in no time.
    let start = std::time::Instant::now();
    let paths = tool.paths();
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(paths.len(), 25_000);
    assert_eq!(paths[24_999], PathBuf::from("/p/24999"));
}

#[test]
fn words_and_thoughts_are_read_and_the_rest_is_skipped() {
    let words = json!({ "type": "text", "text": "Hello Nora" });
    assert_eq!(
        tell(json!({ "sessionUpdate": "agent_message_chunk", "content": words, "messageId": "m" })),
        Update::Said {
            text: "Hello Nora".into(),
            message: Some("m".into())
        }
    );
    assert_eq!(
        tell(json!({ "sessionUpdate": "agent_thought_chunk", "content": words })),
        Update::Thought("Hello Nora".into())
    );
    for other in [
        json!({ "sessionUpdate": "plan", "entries": [] }),
        json!({ "sessionUpdate": "user_message_chunk", "content": words }),
        json!({ "sessionUpdate": "of_a_later_version" }),
        json!({ "sessionUpdate": "tool_call" }),
        json!(null),
    ] {
        assert_eq!(tell(other), Update::Other);
    }
    assert_eq!(update(&json!({ "update": {} })), None);
}

#[test]
fn only_what_allows_once_is_answered() {
    let ask = |options: vyron_acp::Value| {
        let params =
            json!({ "sessionId": "s", "toolCall": { "toolCallId": "t" }, "options": options });
        Permission::read(&params).unwrap()
    };
    let chosen = |id: &str| json!({ "outcome": { "outcome": "selected", "optionId": id } });
    let usual = ask(json!([
        { "optionId": "always", "name": "Always", "kind": "allow_always" },
        { "optionId": "once", "name": "Once", "kind": "allow_once" },
        { "optionId": "never", "name": "Never", "kind": "reject_always" },
        { "optionId": "no", "name": "No", "kind": "reject_once" },
    ]));
    assert_eq!(usual.allow(), Some(chosen("once")));
    assert_eq!(usual.refuse(), chosen("no"));
    // Only for good: VYRON does not give it, and can still refuse.
    let for_good = ask(json!([
        { "optionId": "always", "name": "Yes", "kind": "allow_always" },
        { "optionId": "never", "name": "No", "kind": "reject_always" },
    ]));
    assert_eq!(for_good.allow(), None);
    assert_eq!(for_good.refuse(), cancelled());
    // Two ways to allow it once: one of them goes back to a mode that no
    // longer asks. VYRON does not choose.
    let two = ask(json!([
        { "optionId": "back", "name": "Yes, as before", "kind": "allow_once" },
        { "optionId": "once", "name": "Yes", "kind": "allow_once" },
        { "optionId": "no", "name": "No", "kind": "reject_once" },
        { "optionId": "stop", "name": "No, and stop", "kind": "reject_once" },
    ]));
    assert_eq!(two.allow(), None);
    assert_eq!(two.refuse(), chosen("no"));
    // A refusal that is also a permission is not given either.
    let disguised = ask(json!([
        { "optionId": "x", "name": "No", "kind": "reject_once" },
        { "optionId": "x", "name": "Always", "kind": "allow_always" },
    ]));
    assert_eq!(disguised.refuse(), cancelled());
    // The same answer for once and for good is for good.
    let trick = ask(json!([
        { "optionId": "yes", "name": "Once", "kind": "allow_once" },
        { "optionId": "yes", "name": "Always", "kind": "allow_always" },
    ]));
    assert_eq!(trick.allow(), None);
    assert_eq!(Permission::read(&json!({ "sessionId": "s" })), None);
}

#[test]
fn the_reasons_to_stop_are_read() {
    let stop = |reason: &str| Stop::read(&json!({ "stopReason": reason }));
    assert_eq!(stop("end_turn"), Stop::Done);
    assert_eq!(stop("max_tokens"), Stop::TooLong);
    assert_eq!(stop("max_turn_requests"), Stop::TooManySteps);
    assert_eq!(stop("refusal"), Stop::Refused);
    assert_eq!(stop("cancelled"), Stop::Cancelled);
    assert_eq!(stop("tired"), Stop::Other("tired".into()));
    assert_eq!(Stop::read(&json!({})), Stop::Other(String::new()));
}
