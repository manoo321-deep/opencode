//! ManooCode limit-ended panel (adapted from upstream's free-limit panel,
//! `packages/app/src/session/composer/free-limit-panel.tsx`).
//!
//! Owner rule: no "you've used your daily messages / resets at …" notice and no
//! subscribe/connect upsell. When the agent's limit is actually exhausted
//! (`provider.free-limit`, `provider.go-limit`, `provider.budget-limit` or
//! `provider.model-budget-limit`), that session stops: further sends in it are
//! blocked (see `session_ended` and the guard in `session/inbox/send.rs`) and
//! this plain panel sits over the composer. Switching the session's model (or
//! connecting a provider) clears the stop; a new session is unaffected. The
//! provider limit itself is fully respected — nothing here retries, rotates
//! accounts/keys, or otherwise works around a quota.

use opencode_kernel::{Feature, KernelBuilder, Slot};
use opencode_kit::servers::ServerKey;
use opencode_ui::palette::{Elevate as _, Pal};
use opencode_ui::style::{UI, UI_MED, dock_w};
use rune::{El, col, text};
use serde_json::Value;
use session_view::composer::{RADIUS, composer_fill};

use crate::servers::runtime::same_peer_key;
use crate::{App, Route};

/// `MAX_RETRY_AFTER_MS` (`usage-exceeded-dialogs.tsx:21`): 45 days.
const MAX_RETRY_AFTER_MS: i64 = 45 * 86_400_000;

pub(crate) static FREE_LIMIT: Slot<FreeLimit> = Slot::new();

#[derive(Debug, Default)]
pub struct FreeLimit {
    /// Servers where a `provider.free-limit` refusal is currently shown.
    hit: Vec<ServerKey>,
    /// Sessions whose agent limit is exhausted: sends are blocked until the
    /// session's model changes or a provider is connected.
    ended: Vec<(ServerKey, String)>,
}

impl FreeLimit {
    fn has(&self, server: &ServerKey) -> bool {
        self.hit.iter().any(|k| same_peer_key(k, server))
    }

    #[cfg(all(target_arch = "wasm32", rune_wasm_split))]
    pub(crate) fn any(&self) -> bool {
        !self.hit.is_empty()
    }
}

/// When a Go usage limit resets (`usage-exceeded-dialogs.tsx:26-41`), or `None` when
/// `retry_after_ms` is missing or out of `[0, 45 days]`.
pub fn limit_reset_at(created_ms: i64, retry_after_ms: Option<i64>) -> Option<i64> {
    let delay = retry_after_ms?;
    if created_ms <= 0 || !(0..=MAX_RETRY_AFTER_MS).contains(&delay) {
        return None;
    }
    created_ms.checked_add(delay)
}

/// Error kinds that mean the agent's limit is actually exhausted.
fn is_limit_exhausted(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some(
            "provider.free-limit"
                | "provider.go-limit"
                | "provider.budget-limit"
                | "provider.model-budget-limit"
        )
    )
}

/// Records a limit-exhausted step failure: the session stops (ManooCode rule
/// above) and, for the free tier, the plain panel shows over the composer.
pub(crate) fn on_step_failed(s: &mut App, session_id: &str, data: &Value) -> bool {
    let kind = data["error"]["type"].as_str();
    if !is_limit_exhausted(kind) {
        return false;
    }
    let server = s.checkout.active_untracked().clone();
    let mut changed = false;
    if !session_id.is_empty() && !session_ended(s, session_id) {
        s.kernel
            .slots
            .get_mut(&FREE_LIMIT)
            .ended
            .push((server.clone(), session_id.to_owned()));
        changed = true;
    }
    if kind == Some("provider.free-limit") && !s.kernel.slots.untracked(&FREE_LIMIT).has(&server) {
        s.kernel.slots.get_mut(&FREE_LIMIT).hit.push(server);
        changed = true;
    }
    #[cfg(all(target_arch = "wasm32", rune_wasm_split))]
    if changed {
        crate::location_missing::split::lazy::maybe_schedule_background_load(s);
    }
    changed
}

/// Whether `session_id`'s chat is stopped because its agent limit ran out.
pub(crate) fn session_ended(s: &App, session_id: &str) -> bool {
    let server = s.checkout.active_untracked();
    s.kernel
        .slots
        .untracked(&FREE_LIMIT)
        .ended
        .iter()
        .any(|(srv, id)| id == session_id && same_peer_key(srv, server))
}

/// Reopens a stopped session (its model changed, so a different limit applies).
pub(crate) fn clear_session(s: &mut App, session_id: &str) {
    if !session_ended(s, session_id) {
        return;
    }
    let server = s.checkout.active_untracked().clone();
    s.kernel
        .slots
        .get_mut(&FREE_LIMIT)
        .ended
        .retain(|(srv, id)| !(id == session_id && same_peer_key(srv, &server)));
}

/// Hides the free-tier panel once the user sends again. A stopped session
/// stays stopped — sending elsewhere does not reopen it.
pub(crate) fn on_send(s: &mut App) {
    let server = s.checkout.active_untracked().clone();
    if s.kernel.slots.try_untracked(&FREE_LIMIT).is_some_and(|f| f.has(&server)) {
        s.kernel
            .slots
            .get_mut(&FREE_LIMIT)
            .hit
            .retain(|k| !same_peer_key(k, &server));
    }
}

/// Clears any recorded free-limit refusal for `server` (or an aliased peer).
pub(crate) fn forget_server(app: &mut App, server: &ServerKey) {
    if !app
        .kernel
        .slots
        .try_untracked(&FREE_LIMIT)
        .is_some_and(|f| f.has(server) || f.ended.iter().any(|(srv, _)| same_peer_key(srv, server)))
    {
        return;
    }
    let slot = app.kernel.slots.get_mut(&FREE_LIMIT);
    slot.hit.retain(|k| !same_peer_key(k, server));
    if slot.hit.is_empty() {
        slot.hit = Vec::new();
    }
    slot.ended.retain(|(srv, _)| !same_peer_key(srv, server));
}

/// Whether the panel shows over a session's composer (`region.tsx:613-620`).
pub(crate) fn shown(s: &App) -> bool {
    let Route::Session { server, id } = &*s.route else {
        return false;
    };
    let active = !s.dock_shown()
        && (session_ended(s, id)
            || (s.kernel.slots.get(&FREE_LIMIT).has(server)
                && !s.composer_ext.pickers.has_paid_provider()));
    #[cfg(all(target_arch = "wasm32", rune_wasm_split))]
    if active {
        crate::location_missing::split::lazy::ensure_free_limit_loading(s);
    }
    active
}

/// `SessionFreeLimitPanel` (`free-limit-panel.tsx:93-132`), shown over the composer while `shown`.
pub(crate) fn panel(p: &Pal) -> El {
    #[cfg(not(all(target_arch = "wasm32", rune_wasm_split)))]
    {
        (crate::location_missing::split::eager_module().free_limit_panel)(p)
    }
    #[cfg(all(target_arch = "wasm32", rune_wasm_split))]
    crate::location_missing::split::lazy::render_free_limit_panel(p)
}

pub(crate) fn panel_ready(p: &Pal) -> El {
    // ManooCode: one plain line, no daily/reset wording, no upsell buttons.
    col()
        .key("session-free-limit")
        .role("status")
        .w_full()
        .max_w(dock_w())
        .corners([RADIUS; 4])
        .box_shadow(Pal::ring_out(p.bg_base))
        .fill(composer_fill(p))
        .elevate(p.raised)
        .padding(8.0)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .pl(6.0)
                .pr(4.0)
                .pt(4.0)
                .pb(4.0)
                .child(text("الليمت خلص · Limit reached").font(UI_MED).color(p.text))
                .child(
                    text("الشات ده وقف. غيّر الموديل أو افتح شات جديد عشان تكمل. · This chat has stopped. Switch model or start a new chat to continue.")
                        .font(UI)
                        .color(p.muted)
                        .wrap(),
                ),
        )
}

/// Kernel feature registration for the Free Limit Reached panel.
pub struct FreeLimitFeature;

impl Feature<App> for FreeLimitFeature {
    fn id(&self) -> &'static str {
        "feature.free_limit"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&FREE_LIMIT);
        #[cfg(all(target_arch = "wasm32", rune_wasm_split))]
        {
            builder.add_setup("composer_undo.waker", super::undo::split::setup_waker);
            builder.add_close("composer_undo.close", super::undo::split::on_close);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
rune_register::register!(crate::scenes::SCENE_LIST: crate::scenes::Scene = [
    ("free-limit", |s| {
        crate::scenes::open_scene(s);
        // Keep only a free OpenCode model so `has_paid_provider()` stays false in the scene.
        s.composer_ext.pickers.catalog.set_provider_order(vec!["opencode".into()]);
        s.composer_ext.pickers.catalog.set_models(vec![
            crate::pickers::Model::new("opencode", "big-pickle", "OpenCode", "Big Pickle")
                .with_free(true)
                .with_tools(true),
        ]);
        let server = s.checkout.active_untracked().clone();
        let slot = s.kernel.slots.get_mut(&FREE_LIMIT);
        if !slot.has(&server) {
            slot.hit.push(server);
        }
    }),
]);
