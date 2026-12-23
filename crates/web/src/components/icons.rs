use leptos::prelude::*;

const POWER_ON: &str = "M8 5v14l11-7z";
const PAUSE: &str = "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z";
const POWER_OFF: &str = "M6 6h12v12H6z";
const CART: &str = "M7 18a2 2 0 1 0 0 4 2 2 0 0 0 0-4zm10 0a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7.2 14.6l.9-1.6h7.4c.7 0 1.4-.4 1.7-1L21 5H5.2l-.9-2H1v2h2l3.6 7.6-1.3 2.4C4.5 16.4 5.5 18 7 18h12v-2H7l.2-1.4z";
const CUP: &str =
    "M4 9h12v7a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4zM16 11h2a2.5 2.5 0 0 1 0 5h-2M8 3v3M12 3v3";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    PowerOn,
    Pause,
    PowerOff,
    Cart,
    Cup,
}

impl IconKind {
    fn path(self) -> &'static str {
        match self {
            IconKind::PowerOn => POWER_ON,
            IconKind::Pause => PAUSE,
            IconKind::PowerOff => POWER_OFF,
            IconKind::Cart => CART,
            IconKind::Cup => CUP,
        }
    }

    fn class_name(self) -> &'static str {
        match self {
            IconKind::Cup => "icon icon-outline",
            _ => "icon",
        }
    }
}

#[component]
pub fn Icon(kind: IconKind) -> impl IntoView {
    view! {
        <svg class=kind.class_name() viewBox="0 0 24 24" aria-hidden="true">
            <path d=kind.path()></path>
        </svg>
    }
}
