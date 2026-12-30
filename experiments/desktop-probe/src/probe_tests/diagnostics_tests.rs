//! The sink of a direct run and its closed list.
use super::*;
use crate::direct;
use std::path::Path;

/// Every line that a quiet run may write after Ready, by file, macro, form and
/// text. The list was ratified with `DEC-079`. A new line here needs the owner.
const CLOSED: &[(&str, &str, &str, &str)] = &[
    ("availability.rs", "same", "", "[DIRECT] Display at {now:?} {levels:?} resumed={resume} interrupted={interrupted}"),
    ("availability.rs", "kept", "PresentStalled", "[DIRECT] Return dispatch={:?} returned={:?} stall={:?} excluded={crossed}"),
    ("availability.rs", "kept", "DisplayFenced", "[DIRECT] Display fenced at {now:?} hidden={} retiring={}"),
    ("availability.rs", "kept", "WakeChecked", "[DIRECT] Wake checked SET sequence={:?}"),
    ("availability.rs", "kept", "WakeRedraw", "[DIRECT] Wake redraw began={began:?} returned={returned:?}"),
    ("direct.rs", "same", "", "[DIRECT] Pace={:?} refresh={refresh:.6} Hz target={:.6} FPS mask_cap={:.6} Hz lag_limit={:?}"),
    ("direct.rs", "kept", "Refusal", "[DIRECT] Refusal at {returned:?} crossed={crossed} prior={}"),
    ("direct.rs", "kept", "Suspended", "[DIRECT] Suspended generation={} ordinal={} pose={:?} recovery_entry={:?} slot={:?}"),
    ("held.rs", "kept", "Carried", "[Held] generation={} pin={k} full_fit_only={} held={}"),
    ("lib.rs", "same", "", "[INSTANCE] Another owner exists on screen {screen_num}; refusing duplicate launch"),
    ("lib.rs", "same", "", "[ERROR] Pointer release remains unconfirmed; connection teardown is best effort only"),
    ("lib.rs", "kept", "Class", "[ERROR]"),
    ("lib.rs", "kept", "Fence", "[INPUT FENCE] {step}: {error}"),
    ("lib.rs", "kept", "Cancelled", "[INPUT] Cancelling gesture: {reason}"),
    ("lib.rs", "same", "", "[MENU] Dismissed"),
    ("lib.rs", "same", "", "[MENU] Quit selected"),
    ("lib.rs", "kept", "MenuCaptureDenied", "[WARN] Menu pointer capture denied: {status:?}"),
    ("lib.rs", "kept", "MenuOpened", "[MENU] Opened popup 0x{popup_window:x}"),
    ("lib.rs", "failed", "", "[INPUT] Frame authority safety cleanup"),
    ("lib.rs", "same", "", "[LAYER] Operation ended: {reason}; target={:?}, last readable={:?}, phase={:?}"),
    ("lib.rs", "same", "", "[LAYER] Unverifiable state: {reason:?}; last readable={:?}"),
    ("lib.rs", "same", "", "[LAYER] Required advertised support {:?} unavailable: {support:?}"),
    ("lib.rs", "same", "", "[LAYER] Property observation failed: {reason}"),
    ("lib.rs", "same", "", "[LAYER] Request {target:?} rejected: busy with {:?}"),
    ("lib.rs", "same", "", "[LAYER] Requested {target:?}"),
    ("lib.rs", "same", "", "[LAYER] Fresh observed state: {observed:?}"),
    ("lib.rs", "same", "", "[LAYER] X11 checked {mutation:?}; awaiting fresh WM state"),
    ("lib.rs", "same", "", "[LAYER] Fresh observed state: {observed:?}"),
    ("lib.rs", "same", "", "[LAYER] Already matches {:?}; no mutation or support proof"),
    ("lib.rs", "same", "", "[LAYER] Confirmed property state {:?}; visual stacking requires owner observation"),
    ("lib.rs", "same", "", "[LAYER] Timeout: target={:?}, last readable={:?}, phase={phase:?}; no retry"),
    ("lib.rs", "failed", "", "[HERE] Destination evidence"),
    ("lib.rs", "failed", "", "[BRING TOP] Input safety cleanup"),
    ("lib.rs", "failed", "", "[HERE] Input safety cleanup"),
    ("lib.rs", "failed", "", "[HERE] Terminal reply after failure"),
    ("lib.rs", "failed", "", "[SHOW] Input safety cleanup"),
    ("lib.rs", "same", "", "[CONTROL] {origin:?} {command} Busy"),
    ("lib.rs", "same", "", "[CONTROL] {origin:?} {command} Busy"),
    ("lib.rs", "same", "", "[CONTROL] Character Busy"),
    ("lib.rs", "failed", "", "[CONTROL] Deferring local restoration"),
    ("lib.rs", "failed", "", "[CONTROL] Terminal reply after failure"),
    ("lib.rs", "failed", "", "[CONTROL] Fatal completion"),
    ("lib.rs", "failed", "", "[INPUT] Deferred restoration safety cleanup"),
    ("lib.rs", "same", "", "[LAYER] Request {target:?} rejected: remote operation is Busy"),
    ("lib.rs", "same", "", "[LIFECYCLE] Body externally destroyed; shutting down"),
    ("lib.rs", "kept", "DragStarted", "[INPUT] Drag started; target origin {target}"),
    ("lib.rs", "kept", "DragReleased", "[INPUT] Drag released at requested origin {target}"),
    ("lib.rs", "kept", "DisplayRestored", "[DIRECT] Display restored at {now:?}"),
    ("lib.rs", "same", "", "[LIFECYCLE] Control endpoint lost; shutting down without reacquisition"),
    ("runtime_input.rs", "same", "", "[INPUT] Left gesture captured"),
    ("runtime_input.rs", "kept", "CaptureDenied", "[WARN] Pointer capture denied: {status:?}"),
    ("runtime_input.rs", "same", "", "[INPUT] Right opening gesture pending"),
    ("runtime_presentation.rs", "failed", "", "[INPUT] Frame authority safety cleanup"),
    ("settings.rs", "failed", "", "[SETTINGS] Save failed"),
    ("x11/control.rs", "same", "", "[INSTANCE] Own screen {} selection via control 0x{control:x}, server timestamp {time}; Starting"),
    ("x11/control.rs", "same", "", "[CONTROL] {origin:?} {:?} {:?}"),
    ("x11/control.rs", "same", "", "[CONTROL] {:?} {} {:?} {:?}"),
    ("x11/control.rs", "same", "", "[CONTROL] {:?} {} cancelled during shutdown"),
    ("x11/menu.rs", "failed", "", "[WARN] Cannot size menu"),
    ("x11/menu.rs", "failed", "", "[WARN] Cannot place menu"),
    ("x11/monitors.rs", "same", "", "[WARN] _NET_WORKAREA absent; using selected-monitor bounds"),
    ("x11/monitors.rs", "same", "", "[WARN] _NET_CURRENT_DESKTOP absent; using desktop 0"),
    ("x11/monitors.rs", "same", "", "[DIRECT] Retained monitor 0x{:x} rate={rate:.6} Hz fallback={fallback} active_output_rates={rates:?}"),
    ("x11/monitors.rs", "kept", "Failed", "[DIRECT] RandR mode data unavailable"),
    ("x11/resource.rs", "failed", "", "[ERROR] Cleanup acknowledgement failed"),
];

/// Functions that never run beside a direct character.
const OTHERS: &[(&str, &str)] = &[
    ("cli.rs", "print_help"),
    ("lib.rs", "run_cli"),
    ("lib.rs", "run_diagnostics"),
    // Only in the managed fixture, which has no presenter.
    ("lib.rs", "log_final"),
    // The two places that write.
    ("developer_input.rs", "write_action"),
    ("diagnostics.rs", "emit"),
];

/// The production part of every source file on the direct path.
fn sources() -> Vec<(String, String)> {
    fn walk(root: &Path, at: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            if path.is_dir() {
                if !["bin", "probe_tests"].contains(&name.as_str()) {
                    walk(root, &path, found);
                }
            } else if name.ends_with(".rs")
                && !name.ends_with("tests.rs")
                && !name.starts_with("managed_")
                && name != "main.rs"
            {
                let text = std::fs::read_to_string(&path).unwrap();
                let end = (text.match_indices("#[cfg(test)]\nmod "))
                    .find(|(at, _)| {
                        let line = text[at + 13..].lines().next().unwrap();
                        line.ends_with('{')
                    })
                    .map_or(text.len(), |(at, _)| at);
                let code: Vec<&str> = (text[..end].lines())
                    .map(|line| {
                        if line.trim_start().starts_with("//") {
                            ""
                        } else {
                            line
                        }
                    })
                    .collect();
                found.push((name, code.join("\n")));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    walk(&root, &root, &mut found);
    found.sort();
    assert!(found.len() > 35);
    found
}

fn around(text: &str, at: usize) -> &str {
    let name = text[..at]
        .rfind("fn ")
        .map_or("", |start| &text[start + 3..at]);
    name.split(['(', '<']).next().unwrap()
}

/// Every place that writes to a stream without the sink.
fn raw(sources: &[(String, String)]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (file, text) in sources {
        for word in [
            "println!(",
            "print!(",
            "dbg!(",
            "stdout()",
            "stderr()",
            "set_hook",
            "/dev/std",
            "/dev/tty",
            "write_action(",
        ] {
            for (at, _) in text.match_indices(word) {
                let before = &text[..at];
                if word != "write_action(" || !before.ends_with("fn ") {
                    found.push((file.clone(), around(text, at).to_owned()));
                }
            }
        }
    }
    found
}

/// Every use of a macro that keeps a line: file, macro, form, text.
fn kept(sources: &[(String, String)]) -> Vec<(String, String, String, String)> {
    let mut found = Vec::new();
    for (file, text) in sources.iter().filter(|(file, _)| file != "diagnostics.rs") {
        let mut here = Vec::new();
        for word in ["kept", "same", "failed"] {
            for (at, _) in text.match_indices(&format!("{word}!(")) {
                let call = &text[at..];
                let open = call.find('"').unwrap();
                let line: String = call[open + 1..].split('"').next().unwrap().into();
                let form = (call[..open].split_once("Kept::")).map_or("", |(_, form)| {
                    form.split(|c: char| !c.is_alphanumeric()).next().unwrap()
                });
                here.push((at, (file.clone(), word.to_owned(), form.to_owned(), line)));
            }
        }
        here.sort();
        found.extend(here.into_iter().map(|(_, call)| call));
    }
    found
}

fn closed(sources: &[(String, String)]) -> bool {
    let expected = (CLOSED.iter())
        .map(|&(file, word, form, line)| (file.into(), word.into(), form.into(), line.into()));
    let mut expected: Vec<(String, String, String, String)> = expected.collect();
    let mut found = kept(sources);
    expected.sort();
    found.sort();
    if found != expected {
        for call in found.iter().filter(|call| !expected.contains(call)) {
            println!("not on the closed list: {call:?}");
        }
    }
    found == expected
}

#[test]
fn nothing_on_the_direct_path_writes_past_the_sink() {
    let mut sources = sources();
    let past = |sources: &[(String, String)]| -> Vec<(String, String)> {
        (raw(sources).into_iter())
            .filter(|(file, name)| !OTHERS.contains(&(file.as_str(), name.as_str())))
            .collect()
    };
    assert_eq!(past(&sources), []);
    // It would be seen.
    let (_, spring) = (sources.iter_mut())
        .find(|(name, _)| name == "held/response.rs")
        .unwrap();
    *spring = spring.replacen("loud!(Err,", "eprintln!(", 1);
    assert_eq!(past(&sources).len(), 1);
}

#[test]
fn only_the_ratified_lines_are_kept() {
    let sources = sources();
    assert!(closed(&sources));
    // Each silent line of the native loop, kept by mistake, would be seen.
    for line in [
        "[DIRECT] Host body availability",
        "[DIRECT] Checked input coverage installed",
        "[DIRECT] Revoked alpha retired",
        "[PLACEMENT] Verified map",
        "[WARN] Movement confirmation mismatch",
        "[SETTINGS] Startup reservation expired",
        "[DIRECT] Final active time",
        "[Held] reset unrepresentable spring",
        "[ERROR] Server release",
        "[ERROR] Caller cleanup",
    ] {
        let mut sources = sources.clone();
        let (_, text) = (sources.iter_mut())
            .find(|(_, text)| text.contains(line))
            .unwrap_or_else(|| panic!("{line}"));
        let at = text.find(line).unwrap();
        let word = text[..at].rfind("loud!(").unwrap();
        assert!(!text[word..at].contains(';'), "{line} is not silent");
        text.replace_range(word..word + 5, "same!");
        assert!(!closed(&sources), "{line}");
    }
}

fn gesture() {
    kept!(
        Out,
        Kept::DragReleased,
        "[INPUT] Drag released at requested origin {}",
        7
    );
    same!(Out, "[MENU] Dismissed");
    loud!(Err, "[Flight] at 7");
    let error: HostError = "place 7".into();
    failed!(Err, "[SETTINGS] Save failed", &error, Fault::SettingsIo);
    failed!(Err, "[SHOW] Input safety cleanup", &error);
}
const TODAY: &str = "[INPUT] Drag released at requested origin 7\n[MENU] Dismissed\n[Flight] at 7\n[SETTINGS] Save failed: place 7\n[SHOW] Input safety cleanup: place 7\n";

#[test]
fn a_run_is_quiet_from_ready_on_and_never_loud_again() {
    // Any other character: as it stands, at any time.
    let (quiet, log) = captured(|| {
        gesture();
        ready();
        gesture();
        quiet()
    });
    assert!(!quiet);
    assert_eq!(log, format!("{TODAY}{TODAY}"));

    let ((), log) = captured(|| {
        arm();
        gesture();
        arm();
        ready();
        gesture();
        arm();
        ready();
        crate::developer_input::diagnostic(format_args!("id=7"));
        panicked(std::panic::Location::caller());
    });
    let fixed = "[INTENT] actions are not logged for this character\n[Held] DESKTOPROOMIE_HELD_TRACE is off for this character\n";
    let after = log
        .strip_prefix(&format!("{fixed}{TODAY}"))
        .expect("loud until Ready");
    let place = after
        .lines()
        .last()
        .unwrap()
        .strip_prefix("[DIRECT] panic at ")
        .unwrap();
    assert!(place.contains("diagnostics_tests.rs:") && !place.contains(' '));
    assert_eq!(
        after.lines().take(4).collect::<Vec<_>>(),
        [
            "[INPUT] Drag released",
            "[MENU] Dismissed",
            "[SETTINGS] Save failed: settings-io",
            "[SHOW] Input safety cleanup: other",
        ]
    );
    assert_eq!(after.lines().count(), 5);
}

#[test]
fn a_reason_that_is_not_listed_is_other() {
    let ((), log) = captured(|| {
        arm();
        ready();
        for reason in [
            "shutdown",
            "QueryPointer confirmed initiating button released",
            "at 7,7",
        ] {
            kept!(
                Out,
                Kept::Cancelled(reason),
                "[INPUT] Cancelling gesture: {reason}"
            );
        }
    });
    let reasons: Vec<_> = (log.lines().skip(2))
        .map(|line| line.strip_prefix("[INPUT] Cancelling gesture: ").unwrap())
        .collect();
    assert_eq!(reasons, ["shutdown", "button released", "other"]);
}

#[test]
fn an_error_has_the_class_of_its_origin_and_keeps_its_text() {
    let text = |fault: Fault| fault.attach("text 7");
    // Without one it is `other`, and nothing is attached.
    let plain: HostError = "text 7".into();
    assert_eq!(Fault::of(&*plain), Fault::Other);
    for fault in [
        Fault::WsiSurfaceLost,
        Fault::BodyResized,
        Fault::AlphaTimeout,
    ] {
        let error = text(fault);
        assert_eq!(
            (Fault::of(&*error), error.to_string()),
            (fault, "text 7".into())
        );
        assert_eq!(format!("{error:?}"), format!("{plain:?}"));
        // The first one counts, also through the presenter's boundary.
        assert_eq!(Fault::of(&*Fault::X11Io.attach(text(fault))), fault);
        let passed = direct::call("present", || Err::<(), _>(text(fault))).unwrap_err();
        assert_eq!(Fault::of(&*passed), fault);
        assert_eq!(passed.to_string(), "Direct presenter present: text 7");
    }
    for (phase, fault) in [
        ("present", Fault::PresenterPresent),
        ("wake redraw", Fault::PresenterPresent),
        ("alpha poll", Fault::PresenterPresent),
        ("retire alpha", Fault::PresenterPresent),
        ("reaction", Fault::PresenterReactionContract),
        ("region", Fault::PresenterRegionContract),
        ("setup", Fault::Other),
        ("shutdown", Fault::Other),
    ] {
        let error = direct::call(phase, || Err::<(), _>("text 7".into())).unwrap_err();
        assert_eq!(Fault::of(&*error), fault, "{phase}");
        assert_eq!(
            error.to_string(),
            format!("Direct presenter {phase}: text 7")
        );
        let error = direct::call(phase, || -> Result<(), _> { panic!("text 7") }).unwrap_err();
        assert_eq!(Fault::of(&*error), Fault::PresenterPanic);
        assert_eq!(
            error.to_string(),
            format!("Direct presenter {phase} panicked: text 7")
        );
    }
    // A type of its own stays what it is.
    let typed: HostError = Box::new(x11rb::errors::ConnectionError::UnknownError);
    let typed = Fault::Other.attach(typed);
    assert_eq!(Fault::of(&*typed), Fault::X11Io);
    assert!(Fault::BodyResized
        .attach(typed)
        .is::<x11rb::errors::ConnectionError>());
}
