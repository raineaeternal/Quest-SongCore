//! `TelemetryHooks.cpp`: replaces every telemetry sender with nothing.
//! `#[hook]` only treats a parameter named `this` as the receiver, hence the
//! `allow`s.

use bs_cordl::Analytics::Model::TelemetryModel;
use bs_cordl::BeatGames::Analytics::AnalyticsEventsDispatcher;
use bs_cordl::BeatGames::Analytics::Events::TelemetryEventSender;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString};

pub fn install() {
    install!(
        send_telemetry_event,
        send_app_loading_event,
        send_level_loading_event,
        set_event_dispatcher,
    );
}

#[hook(
    "BeatGames.Analytics.Events",
    "TelemetryEventSender",
    "SendTelemetryEvent"
)]
#[allow(unused_variables)]
fn send_telemetry_event(
    this: &mut TelemetryEventSender,
    _event_name: Gc<Il2CppString>,
    _event_family: Gc<Il2CppString>,
    _string_value: Gc<Il2CppString>,
    _int_value: i32,
    _duration_ms: i32,
    _tags: Gc<Il2CppArray<Gc<Il2CppString>>>,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SendAppLoadingEvent")]
#[allow(unused_variables)]
fn send_app_loading_event(
    this: &mut TelemetryModel,
    _event_name: Gc<Il2CppString>,
    _duration_ms: i32,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SendLevelLoadingEvent")]
#[allow(unused_variables)]
fn send_level_loading_event(
    this: &mut TelemetryModel,
    _event_name: Gc<Il2CppString>,
    _level_key: Gc<Il2CppString>,
    _duration_ms: i32,
    _int_value: i32,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SetEventDispatcher")]
#[allow(unused_variables)]
fn set_event_dispatcher(this: &mut TelemetryModel, _dispatcher: Gc<AnalyticsEventsDispatcher>) {}
