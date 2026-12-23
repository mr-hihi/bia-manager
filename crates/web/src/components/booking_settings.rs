use bia_core::booking::BookingSettings;
use bia_core::perm;
use bia_core::sync::paths;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{use_api, use_auth};
use crate::sync::use_sync;

#[derive(Clone, Copy)]
pub struct BookingSettingsCache {
    settings: RwSignal<BookingSettings>,
}

impl BookingSettingsCache {
    pub fn get(&self) -> BookingSettings {
        self.settings.get()
    }

    pub fn get_untracked(&self) -> BookingSettings {
        self.settings.get_untracked()
    }

    pub fn replace(&self, settings: BookingSettings) {
        self.settings.set(settings);
    }
}

pub fn provide_booking_settings() {
    let cache = BookingSettingsCache {
        settings: RwSignal::new(BookingSettings::default()),
    };
    provide_context(cache);
    let sync = use_sync();
    let auth = use_auth();
    let api = use_api();
    Effect::new(move |_| {
        let can_read = auth.can(perm::BANHANG_DATBAN_XEM) || auth.can(perm::BANHANG_DATBAN_CAIDAT);
        if !(sync.online.get() && can_read) {
            return;
        }
        spawn_local(async move {
            match api.get::<BookingSettings>(paths::BOOKING_SETTINGS).await {
                Ok(settings) => cache.replace(settings),
                Err(error) => {
                    leptos::logging::warn!("Cannot load the booking settings: {error}");
                }
            }
        });
    });
}

pub fn use_booking_settings() -> BookingSettingsCache {
    expect_context::<BookingSettingsCache>()
}
