//! The main menu's two-way switch between Plain and Developer.

use dot_core::window::mode::{Mode, from_name, name};

/// The Plain / Developer switch, for the main menu under the three circles: picking one
/// calls `on_change` with it.
pub fn switcher(now: Mode, on_change: impl Fn(Mode) + 'static) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder()
        .halign(gtk::Align::Center)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    for (name, label) in [("plain", "Plain"), ("developer", "Developer")] {
        group.add(adw::Toggle::builder().name(name).label(label).build());
    }
    group.set_active_name(Some(name(now)));
    group.connect_active_name_notify(move |g| {
        on_change(from_name(g.active_name().as_deref()));
    });
    group
}
