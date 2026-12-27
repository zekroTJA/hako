//! The shared icons (`hako_lib::icons`) as Rune ones.

use hako_lib::icons;
use rune::Icon;

macro_rules! icons {
    ($($name:ident)*) => {
        $(pub static $name: Icon = Icon {
            name: icons::$name.name,
            view: 16.0,
            body: icons::$name.body,
        };)*
    };
}

icons! {
    PLUS SEARCH GRAPH NOTE FOLDER FOLDER_PLUS CHEVRON_RIGHT CHEVRON_DOWN TRASH SETTINGS SIDEBAR SYNC COMMIT CODE EYE EYE_OFF TAG LINK CLOSE BACK PLAY PAUSE IMAGE HISTORY MAXIMIZE RESIZE DIFF ZEN COPY CHECK RESET CHEVRON_UP CHAT SEND STOP PENCIL EJECT WARNING KEY
}
