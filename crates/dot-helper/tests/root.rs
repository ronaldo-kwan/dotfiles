//! The app's way to root (dot-core's Root) with the real helper, started as you: it answers,
//! and refuses anything but a ping, since it isn't root.

use dot_core::root::Root;
use dot_core::ui::{Event, Recorder};
use dot_privileged::{AptAction, Op};

#[test]
fn the_helper_refuses_root_work_when_it_isnt_root() {
    // Only as a normal user: as root (GitHub's containers) the helper does the work.
    if dot_privileged::effective_uid() == 0 {
        eprintln!("skipped: running as root, where the helper does root work");
        return;
    }
    let ui = Recorder::default();
    let root = Root::unprivileged(env!("CARGO_BIN_EXE_dot-helper").into());
    let update = Op::AptGet {
        action: AptAction::Update,
        packages: vec![],
    };
    assert!(!root.run(&ui, update.clone()));
    // The same helper answers the next one too (it's kept for the run).
    assert!(!root.run(&ui, update));
    let warned: Vec<_> = ui
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Warn(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(
        warned,
        ["the root helper refused: the helper isn't running as root"; 2]
    );
}
