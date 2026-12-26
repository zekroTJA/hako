//! The notification about a new version, and the "Updates" section of the settings.

use rune::{El, Tx, col, row, spacer, text};
use rune_kit::Switch;

use crate::app::App;
use crate::theme::Theme;
use crate::ui::button;
use crate::ui::dialogs::{section, setting};
use crate::update::{Status, VERSION};

/// The card at the bottom right, while there's a new version to tell about.
pub fn notification(s: &App, t: &Theme) -> Option<El> {
    let release = s.updates.release().filter(|_| s.updates.notify)?;
    let mut actions = row().mt(10.0).gap(6.0).items_center().child(button(
        t,
        "update-download",
        "Download",
        true,
        |s: &mut App, tx| s.download_update(tx),
    ));
    actions = actions.child(quiet(t, "update-hide", "Hide", |s, _| {
        s.updates.notify = false;
    }));
    // Nothing to disable once it was turned off in the settings.
    if s.cfg.check_updates {
        actions = actions.child(quiet(
            t,
            "update-disable",
            "Disable update check",
            |s, _| {
                s.updates.notify = false;
                s.set_auto_update_check(false);
            },
        ));
    }
    let card = col()
        .key("update-notification")
        .role("status")
        .label("Update available")
        .px(14.0)
        .py(14.0)
        .gap(2.0)
        .radius(12.0)
        .fill(if t.dark { t.panel.mix(t.text, 0.06) } else { t.bg })
        .border(1.0, t.border)
        .shadow(8.0, 24.0, rune::Color::BLACK.alpha(0.18))
        .child(
            text(format!("Hako {} is available", release.version))
                .font(t.ui_medium())
                .color(t.text),
        )
        .child(
            text(format!("You have version {VERSION}."))
                .font(t.small())
                .color(t.muted),
        )
        .child(actions);
    Some(
        col()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .px(18.0)
            .py(18.0)
            .items_end()
            .child(spacer())
            .child(card),
    )
}

/// A button that stays in the background beside a primary one.
fn quiet(t: &Theme, key: &str, label: &str, on: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .px(10.0)
        .h(32.0)
        .center()
        .radius(8.0)
        .hover_fill(t.hover)
        .focusable(true)
        .child(text(label.to_owned()).font(t.ui()).color(t.muted))
        .on_press(on)
}

/// The settings: this version, a check by hand, and whether to check on startup.
pub fn settings(s: &App, t: &Theme) -> Vec<El> {
    let detail = match &s.updates.status {
        Status::Unknown => "See whether a newer version is out.".to_owned(),
        Status::Checking => "Checking for updates…".to_owned(),
        Status::UpToDate => "This is the latest version.".to_owned(),
        Status::Available(r) => format!("Version {} is available.", r.version),
        Status::Failed(e) => format!("Couldn't check for updates: {e}."),
    };
    let mut buttons = row().gap(8.0).items_center().child(button(
        t,
        "update-check",
        "Check now",
        false,
        |s: &mut App, _| s.check_updates(false),
    ));
    if s.updates.release().is_some() {
        buttons = buttons.child(button(
            t,
            "settings-download",
            "Download",
            true,
            |s: &mut App, tx| s.download_update(tx),
        ));
    }
    let auto = Switch::new(s.cfg.check_updates)
        .key("update-auto")
        .label("Check for updates on startup")
        .hide_label()
        .on_toggle(|s: &mut App| s.set_auto_update_check(!s.cfg.check_updates))
        .build(&t.kit);
    vec![
        section(t, "Updates"),
        setting(t, &format!("Hako {VERSION}"), &detail, buttons),
        setting(
            t,
            "Check on startup",
            "Ask GitHub for a newer version when Hako starts.",
            auto,
        ),
    ]
}
