//! The app's hotkeys: what each one does, its default keys, and the user's own choices, kept in
//! the app config as `"hotkeys": {"graph": "mod+shift+g"}` (`mod` is ⌘ on macOS, Ctrl elsewhere).
//! Only hotkeys that differ from the defaults are stored, so resetting one just removes it.

use std::collections::BTreeMap;

use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Keybind, Tx};
use serde::{Deserialize, Serialize};

use crate::app::{App, Overlay};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Search,
    Find,
    NewNote,
    Raw,
    Graph,
    Chat,
    History,
    Sidebar,
    Zen,
    LargerText,
    SmallerText,
    ResetText,
    Back,
    Forward,
    Commit,
    Sync,
    Settings,
    Bold,
    Italic,
    Strikethrough,
    BulletList,
    NumberedList,
    CheckboxList,
    Table,
}

impl Action {
    /// Every action, in the order the settings list them.
    pub const ALL: [Action; 24] = [
        Action::Search,
        Action::Find,
        Action::NewNote,
        Action::Raw,
        Action::Graph,
        Action::Chat,
        Action::History,
        Action::Sidebar,
        Action::Zen,
        Action::LargerText,
        Action::SmallerText,
        Action::ResetText,
        Action::Back,
        Action::Forward,
        Action::Commit,
        Action::Sync,
        Action::Settings,
        Action::Bold,
        Action::Italic,
        Action::Strikethrough,
        Action::BulletList,
        Action::NumberedList,
        Action::CheckboxList,
        Action::Table,
    ];

    /// The name in the config file.
    pub fn id(self) -> &'static str {
        match self {
            Action::Search => "search",
            Action::Find => "find",
            Action::NewNote => "new-note",
            Action::Raw => "raw-markdown",
            Action::Graph => "graph",
            Action::Chat => "chat",
            Action::History => "history",
            Action::Sidebar => "sidebar",
            Action::Zen => "zen",
            Action::LargerText => "larger-text",
            Action::SmallerText => "smaller-text",
            Action::ResetText => "reset-text",
            Action::Back => "back",
            Action::Forward => "forward",
            Action::Commit => "commit",
            Action::Sync => "sync",
            Action::Settings => "settings",
            Action::Bold => "bold",
            Action::Italic => "italic",
            Action::Strikethrough => "strikethrough",
            Action::BulletList => "bullet-list",
            Action::NumberedList => "numbered-list",
            Action::CheckboxList => "checkbox-list",
            Action::Table => "table",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Action::Search => "Search",
            Action::Find => "Find in note or graph",
            Action::NewNote => "New note",
            Action::Raw => "Raw markdown",
            Action::Graph => "Graph",
            Action::Chat => "Chat",
            Action::History => "Version history",
            Action::Sidebar => "Toggle sidebar",
            Action::Zen => "Zen mode",
            Action::LargerText => "Larger text",
            Action::SmallerText => "Smaller text",
            Action::ResetText => "Default text size",
            Action::Back => "Go back",
            Action::Forward => "Go forward",
            Action::Commit => "Commit now",
            Action::Sync => "Commit and sync",
            Action::Settings => "Settings",
            Action::Bold => "Bold",
            Action::Italic => "Italic",
            Action::Strikethrough => "Strikethrough",
            Action::BulletList => "Bullet list",
            Action::NumberedList => "Numbered list",
            Action::CheckboxList => "Checkbox list",
            Action::Table => "Insert table",
        }
    }

    fn default_spec(self, platform: KeyPlatform) -> &'static str {
        let mac = platform == KeyPlatform::Mac;
        match self {
            Action::Search => "mod+k, mod+p, mod+o",
            Action::Find => "mod+f",
            Action::NewNote => "mod+n",
            Action::Raw => "mod+e",
            Action::Graph => "mod+g",
            Action::Chat => "mod+shift+a",
            // ⌘H hides the app on macOS.
            Action::History if mac => "mod+shift+h",
            Action::History => "mod+h",
            Action::Sidebar => "mod+\\, mod+shift+b",
            Action::Zen => "mod+shift+f",
            // Where + needs Shift, as on a US layout, its key works without it too.
            Action::LargerText => "mod+plus, mod+equal",
            Action::SmallerText => "mod+minus",
            Action::ResetText => "mod+0",
            // Option+arrow moves by word on macOS.
            Action::Back if mac => "mod+[",
            Action::Back => "alt+left",
            Action::Forward if mac => "mod+]",
            Action::Forward => "alt+right",
            Action::Commit => "mod+s",
            Action::Sync => "mod+shift+s",
            Action::Settings => "mod+comma",
            Action::Bold => "mod+b",
            Action::Italic => "mod+i",
            Action::Strikethrough => "mod+shift+x",
            Action::BulletList => "mod+u",
            Action::NumberedList => "mod+l",
            Action::CheckboxList => "mod+shift+c",
            Action::Table => "mod+t",
        }
    }

    pub fn default_keys(self) -> Keybind {
        Keybind::new(self.default_spec(KeyPlatform::current()))
    }

    /// Works on the note's text, so the editor handles it (`ui::editor::format_key`) and it does
    /// nothing elsewhere.
    pub fn formats(self) -> bool {
        matches!(
            self,
            Action::Bold
                | Action::Italic
                | Action::Strikethrough
                | Action::BulletList
                | Action::NumberedList
                | Action::CheckboxList
                | Action::Table
        )
    }
}

/// The user's own hotkeys, by action id. Ids this version doesn't know are kept as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Hotkeys(BTreeMap<String, String>);

impl Hotkeys {
    fn custom(&self, a: Action) -> Option<Keybind> {
        self.0.get(a.id())?.parse().ok()
    }

    /// The keys that trigger `a`: the user's, else (or if theirs don't parse) the defaults.
    pub fn keys(&self, a: Action) -> Keybind {
        self.custom(a).unwrap_or_else(|| a.default_keys())
    }

    pub fn is_custom(&self, a: Action) -> bool {
        self.0.contains_key(a.id())
    }

    pub fn any_custom(&self) -> bool {
        !self.0.is_empty()
    }

    /// The action `ev` triggers. The user's own keys go first: a default added in a newer
    /// version may use the same ones.
    pub fn action(&self, ev: &KeyEvent, tx: &Tx) -> Option<Action> {
        let hit = |a: &Action| self.keys(*a).matches_tx(ev, tx);
        let own = Action::ALL.into_iter().filter(|a| self.is_custom(*a));
        own.chain(Action::ALL).find(hit)
    }

    /// The main keys of `a` as shown to the user ("⌘K", "Ctrl+K"); empty when it has none.
    pub fn label(&self, a: Action) -> String {
        self.keys(a).label()
    }

    /// Every combination that triggers `a`.
    pub fn full_label(&self, a: Action) -> String {
        let keys = self.keys(a);
        let labels: Vec<String> = keys.chords().iter().map(Chord::label).collect();
        if labels.is_empty() { "None".to_owned() } else { labels.join("  ") }
    }

    /// `text` with the keys of `a` after it, for tooltips: "Search (Ctrl+K)".
    pub fn hint(&self, text: &str, a: Action) -> String {
        match self.label(a) {
            k if k.is_empty() => text.to_owned(),
            k => format!("{text} ({k})"),
        }
    }

    /// Another action that already uses one of `keys`, and which of them.
    fn conflict(&self, a: Action, keys: &Keybind) -> Option<(Action, Chord)> {
        let p = KeyPlatform::current();
        Action::ALL.into_iter().filter(|b| *b != a).find_map(|b| {
            let theirs = self.keys(b);
            let taken = |c: &&Chord| theirs.chords().iter().any(|t| t.same_keys(c, p));
            keys.chords().iter().find(taken).map(|c| (b, *c))
        })
    }

    fn free(&self, a: Action, keys: &Keybind) -> Result<(), String> {
        match self.conflict(a, keys) {
            Some((b, c)) => Err(format!("{} is used by “{}”", c.label(), b.title())),
            None => Ok(()),
        }
    }

    /// Makes `chord` the only keys of `a`, unless another action uses it.
    pub fn set(&mut self, a: Action, chord: Chord) -> Result<(), String> {
        let default = a.default_keys();
        let main = default
            .chords()
            .first()
            .is_some_and(|c| c.same_keys(&chord, KeyPlatform::current()));
        // Picking the default again is a reset, when its alternatives are still free too.
        if main && self.reset(a).is_ok() {
            return Ok(());
        }
        self.free(a, &chord.into())?;
        self.0.insert(a.id().to_owned(), chord.to_string());
        Ok(())
    }

    /// Back to the default keys of `a`, unless another action has taken them.
    pub fn reset(&mut self, a: Action) -> Result<(), String> {
        self.free(a, &a.default_keys())?;
        self.0.remove(a.id());
        Ok(())
    }

    pub fn reset_all(&mut self) {
        self.0.clear();
    }
}

/// Keys that mean something fixed: editing text, switching workspaces, following a link, and
/// what the system takes.
fn reserved(chord: &Chord, platform: KeyPlatform) -> bool {
    let fixed = "mod+c, mod+x, mod+v, mod+a, mod+z, mod+shift+z, mod+enter, \
                 mod+1, mod+2, mod+3, mod+4, mod+5, mod+6, mod+7, mod+8, mod+9";
    let system = if platform == KeyPlatform::Mac {
        "mod+q, mod+w, mod+m, mod+h, mod+alt+h, ctrl+mod+f"
    } else {
        "mod+y, alt+f4, alt+space, shift+f10"
    };
    [fixed, system].iter().any(|spec| {
        Keybind::new(spec)
            .chords()
            .iter()
            .any(|c| c.same_keys(chord, platform))
    })
}

/// The chord for a key press, if it can be a hotkey; else why not. `base` is the character the
/// key types without modifiers (`Tx::key_base`), so ⇧⌘7 is that on every layout.
fn chord_from(ev: &KeyEvent, base: Option<char>, platform: KeyPlatform) -> Result<Chord, String> {
    let mac = platform == KeyPlatform::Mac;
    let m = ev.mods;
    // Off macOS Ctrl is the primary modifier.
    let primary = m.cmd || (m.ctrl && !mac);
    let ctrl = m.ctrl && mac;
    let typed = |c: char| ChordKey::Char(base.filter(char::is_ascii).unwrap_or(c));
    let key = match &ev.key {
        Key::Command(c) => typed(*c),
        Key::Text(t) => {
            let mut chars = t.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => typed(c),
                _ => return Err("That key can't be a hotkey".to_owned()),
            }
        }
        Key::Function(n) => ChordKey::Function(*n),
        Key::Enter => ChordKey::Enter,
        Key::Tab => ChordKey::Tab,
        Key::Backspace => ChordKey::Backspace,
        Key::Delete => ChordKey::Delete,
        Key::Insert => ChordKey::Insert,
        Key::Home => ChordKey::Home,
        Key::End => ChordKey::End,
        Key::PageUp => ChordKey::PageUp,
        Key::PageDown => ChordKey::PageDown,
        Key::Left => ChordKey::Left,
        Key::Right => ChordKey::Right,
        Key::Up => ChordKey::Up,
        Key::Down => ChordKey::Down,
        _ => return Err("That key can't be a hotkey".to_owned()),
    };
    let mut chord = Chord::new(key);
    for (held, with) in [
        (primary, ChordMod::Primary),
        (ctrl, ChordMod::Ctrl),
        (m.alt, ChordMod::Alt),
        (m.shift, ChordMod::Shift),
        (m.logo && !mac, ChordMod::Super),
    ] {
        if held {
            chord = chord.with(with);
        }
    }
    match key {
        ChordKey::Function(_) => {}
        // Ctrl+Alt is AltGr on Windows: this combination types a character on the user's layout.
        ChordKey::Char(_) if !mac && primary && m.alt && matches!(ev.key, Key::Text(_)) => {
            return Err("That combination types a character".to_owned());
        }
        // Option types characters on macOS.
        ChordKey::Char(_) if primary || ctrl || (m.alt && !mac) => {}
        ChordKey::Char(_) if mac => return Err("Add ⌘ or ⌃, or use a function key".to_owned()),
        ChordKey::Char(_) => return Err("Add Ctrl or Alt, or use a function key".to_owned()),
        // Arrows, Delete, Enter and the like edit text with most single modifiers.
        _ if (primary && m.alt) || ctrl || (m.alt && !mac) => {}
        _ if mac => return Err("Add ⌃ or ⌥⌘ to that key".to_owned()),
        _ => return Err("Add Alt to that key".to_owned()),
    }
    if reserved(&chord, platform) {
        return Err(format!("{} is reserved", chord.label_on(platform)));
    }
    Ok(chord)
}

/// The key of the settings button that shows and records the hotkey of `a`.
pub fn button_key(a: Action) -> String {
    format!("hotkey-{}", a.id())
}

impl App {
    /// The settings button of `a` was pressed: waits for its new keys, or stops waiting.
    pub fn record_hotkey(&mut self, a: Action, tx: &mut Tx) {
        let on = self.settings.recording != Some(a);
        self.settings.recording = on.then_some(a);
        self.settings.hotkey_error = None;
        tx.focus(button_key(a), false);
    }

    /// While a hotkey is being recorded, takes the next key press for it. Runs before every
    /// other key handler, so keys that already do something can be picked (or refused) too.
    pub fn record_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(a) = self.settings.recording else {
            return false;
        };
        // The dialog closed or another control took the focus.
        if !matches!(self.overlay, Overlay::Settings)
            || tx.focused().is_some_and(|f| f != button_key(a))
        {
            self.settings.recording = None;
            return false;
        }
        if ev.key == Key::Escape {
            self.settings.recording = None;
            self.settings.hotkey_error = None;
            return true;
        }
        let set = chord_from(ev, tx.key_base(), KeyPlatform::current())
            .and_then(|c| self.cfg.hotkeys.set(a, c));
        self.hotkey_result(a, set);
        true
    }

    pub fn reset_hotkey(&mut self, a: Action) {
        self.settings.recording = None;
        let r = self.cfg.hotkeys.reset(a);
        self.hotkey_result(a, r);
    }

    pub fn reset_hotkeys(&mut self) {
        self.settings.recording = None;
        self.settings.hotkey_error = None;
        self.cfg.hotkeys.reset_all();
        self.save_config();
    }

    /// Saves a changed hotkey, or shows why it wasn't (and keeps waiting for other keys).
    fn hotkey_result(&mut self, a: Action, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.settings.recording = None;
                self.settings.hotkey_error = None;
                self.save_config();
            }
            Err(e) => self.settings.hotkey_error = Some((a, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    const PLATFORMS: [KeyPlatform; 3] =
        [KeyPlatform::Mac, KeyPlatform::Windows, KeyPlatform::Linux];

    fn press(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    #[test]
    fn defaults_are_valid_and_distinct() {
        for p in PLATFORMS {
            let all: Vec<(Action, Chord)> = Action::ALL
                .into_iter()
                .flat_map(|a| {
                    let k = Keybind::new(a.default_spec(p));
                    k.chords().iter().map(|c| (a, *c)).collect::<Vec<_>>()
                })
                .collect();
            for (i, (a, c)) in all.iter().enumerate() {
                assert!(!reserved(c, p), "{a:?} {c} on {p:?}");
                for (b, d) in &all[i + 1..] {
                    assert!(!c.same_keys(d, p), "{a:?} and {b:?} share {c} on {p:?}");
                }
            }
        }
    }

    #[test]
    fn set_and_reset() {
        let mut h = Hotkeys::default();
        h.set(Action::Graph, chord("mod+j")).unwrap();
        assert!(h.is_custom(Action::Graph));
        assert_eq!(h.keys(Action::Graph).chords(), [chord("mod+j")]);
        // Taken keys are refused, and leave the hotkey as it was.
        let e = h.set(Action::NewNote, chord("mod+j")).unwrap_err();
        assert!(e.contains("Graph"), "{e}");
        assert!(!h.is_custom(Action::NewNote));
        // The freed default can be used, and then blocks the reset.
        h.set(Action::NewNote, chord("mod+g")).unwrap();
        assert!(h.reset(Action::Graph).unwrap_err().contains("New note"));
        assert_eq!(h.keys(Action::Graph).chords(), [chord("mod+j")]);
        h.reset(Action::NewNote).unwrap();
        h.reset(Action::Graph).unwrap();
        assert!(!h.any_custom());
        h.set(Action::Graph, chord("f5")).unwrap();
        h.reset_all();
        assert_eq!(h, Hotkeys::default());
    }

    #[test]
    fn picking_the_default_is_a_reset() {
        let mut h = Hotkeys::default();
        h.set(Action::Search, chord("mod+j")).unwrap();
        h.set(Action::Search, chord("mod+k")).unwrap();
        assert!(!h.any_custom());
        // Not when an alternative default has gone to another action.
        h.set(Action::Search, chord("mod+j")).unwrap();
        h.set(Action::Graph, chord("mod+p")).unwrap();
        h.set(Action::Search, chord("mod+k")).unwrap();
        assert_eq!(h.keys(Action::Search).chords(), [chord("mod+k")]);
    }

    #[test]
    fn own_keys_win_over_defaults() {
        // As when a config from before find existed has its keys on another action.
        let h: Hotkeys = serde_json::from_str(r#"{"graph":"mod+f"}"#).unwrap();
        let ev = press(Key::Command('f'), Mods::CMD);
        assert_eq!(h.action(&ev, &Tx::default()), Some(Action::Graph));
        let none = Hotkeys::default();
        assert_eq!(none.action(&ev, &Tx::default()), Some(Action::Find));
    }

    #[test]
    fn text_size_keys_work_on_us_and_german_layouts() {
        let shift_cmd = Mods::CMD | Mods::SHIFT;
        for (c, mods, base, want) in [
            ('=', Mods::CMD, '=', Action::LargerText),
            ('+', shift_cmd, '=', Action::LargerText),
            ('+', Mods::CMD, '+', Action::LargerText),
            ('-', Mods::CMD, '-', Action::SmallerText),
            ('0', Mods::CMD, '0', Action::ResetText),
        ] {
            let ev = press(Key::Command(c), mods);
            for p in PLATFORMS {
                let keys = Keybind::new(want.default_spec(p));
                let hit = |k: &Chord| k.matches_with(&ev, Some(base), None, None, p);
                assert!(keys.chords().iter().any(hit), "{c} on {p:?}");
            }
        }
    }

    #[test]
    fn stored_as_a_plain_map() {
        let mut h = Hotkeys::default();
        h.set(Action::Graph, chord("mod+shift+plus")).unwrap();
        h.set(Action::Settings, chord("mod+shift+comma")).unwrap();
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(
            json,
            r#"{"graph":"mod+shift+plus","settings":"mod+shift+comma"}"#
        );
        assert_eq!(serde_json::from_str::<Hotkeys>(&json).unwrap(), h);
        // Hand-edited: unknown actions are ignored, bad keys give the default, "none" unbinds.
        let h: Hotkeys =
            serde_json::from_str(r#"{"fly":"mod+j","graph":"nope+x","zen":"none"}"#).unwrap();
        assert_eq!(h.keys(Action::Graph), Action::Graph.default_keys());
        assert_eq!(h.hint("Zen mode", Action::Zen), "Zen mode");
    }

    #[test]
    fn recorded_chords_match_the_press() {
        let shift_cmd = Mods::CMD | Mods::SHIFT;
        for (ev, base, want) in [
            (press(Key::Command('j'), Mods::CMD), None, "mod+j"),
            (
                press(Key::Command('j'), shift_cmd),
                Some('j'),
                "mod+shift+j",
            ),
            // Shift+7 types "/" on a German layout.
            (
                press(Key::Command('/'), shift_cmd),
                Some('7'),
                "mod+shift+7",
            ),
            // A Russian layout: the US key in its place.
            (press(Key::Command('j'), Mods::CMD), Some('о'), "mod+j"),
            (press(Key::Function(5), Mods::NONE), None, "f5"),
            (press(Key::Up, Mods::CMD | Mods::ALT), None, "mod+alt+up"),
        ] {
            for p in PLATFORMS {
                let c = chord_from(&ev, base, p).unwrap();
                assert!(c.same_keys(&chord(want), p), "{c} != {want} on {p:?}");
                assert!(c.matches_with(&ev, base, None, None, p), "{c} on {p:?}");
            }
        }
    }

    #[test]
    fn unusable_presses_are_refused() {
        use KeyPlatform::{Mac, Windows};
        let text = |t: &str| Key::Text(t.to_owned());
        for p in PLATFORMS {
            for ev in [
                press(text("a"), Mods::NONE),
                press(text("A"), Mods::SHIFT),
                press(Key::Command('c'), Mods::CMD),
                press(Key::Command('1'), Mods::CMD),
                press(Key::Enter, Mods::CMD),
                press(Key::Left, Mods::CMD),
                press(Key::Tab, Mods::NONE),
            ] {
                assert!(chord_from(&ev, None, p).is_err(), "{ev:?} on {p:?}");
            }
        }
        let alt_d = press(text("d"), Mods::ALT);
        assert!(chord_from(&alt_d, None, Mac).is_err());
        assert!(chord_from(&alt_d, None, Windows).is_ok());
        let alt_gr = press(text("@"), Mods::CMD | Mods::CTRL | Mods::ALT);
        assert!(chord_from(&alt_gr, Some('q'), Windows).is_err());
        assert!(chord_from(&press(Key::Command('q'), Mods::CMD), None, Mac).is_err());
        assert!(chord_from(&press(Key::Command('q'), Mods::CMD), None, Windows).is_ok());
    }
}
