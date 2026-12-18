//! browser-core: platform-independent browser state.
//!
//! Design rules (from MASTER_PROMPT.md, informed by the Search.dmg
//! reference analysis — see `docs/REFERENCE_ANALYSIS.md`):
//! - A saved tab is metadata only. A tab has a renderer handle only while
//!   it is Loading/Active/Background/Sleeping. Restoring 100 saved tabs
//!   must create exactly the renderers that are actually shown.
//! - "Sleeping" is only used when the hosting engine really suspends the
//!   renderer (see `MemoryManager::plan_eviction` + `can_suspend`).
//!   Otherwise the manager discards the renderer (destroys the view and
//!   lazily recreates it on activation) and never calls that "sleeping".
//! - Protected workloads (active media, downloads/uploads, explicit user
//!   protection, the active tab, split-view panels) are never evicted by
//!   the automatic manager. Budgets are soft targets.
//! - This crate has zero dependencies and no clock/OS calls: time is a
//!   caller-supplied logical `u64` seconds value. That makes the policy
//!   deterministic, unit-testable, and cross-compilable to every target
//!   including `aarch64-linux-android`.

use std::fmt;

// ---------------------------------------------------------------- ids

macro_rules! id_type {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
        pub struct $name(pub u64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_type!(
    TabId,
    "Stable identifier of a tab (metadata record, not a renderer)."
);
id_type!(
    ProfileId,
    "Identifier of a profile (isolated cookies/storage/history)."
);
id_type!(
    SpaceId,
    "Identifier of a workspace/space (tab collection inside a profile)."
);
id_type!(
    RendererHandle,
    "Opaque handle owned by the platform engine adapter. Meaningless outside one engine session."
);

// ---------------------------------------------------------------- lifecycle

/// Explicit tab lifecycle. Renderer presence is derived from the state:
/// Loading/Active/Background/Sleeping/Discarding hold a renderer,
/// Unloaded/Discarded/Archived/Crashed do not (a crashed renderer is gone).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabLifecycle {
    Unloaded,
    Loading,
    Active,
    Background,
    Sleeping,
    Discarding,
    Discarded,
    Archived,
    Crashed,
}

impl TabLifecycle {
    pub fn holds_renderer(self) -> bool {
        matches!(
            self,
            TabLifecycle::Loading
                | TabLifecycle::Active
                | TabLifecycle::Background
                | TabLifecycle::Sleeping
                | TabLifecycle::Discarding
        )
    }

    /// Allowed edges of the lifecycle state machine. Same-state is allowed
    /// as an idempotent no-op (callers may re-assert state on resume).
    pub fn can_transition_to(self, to: TabLifecycle) -> bool {
        use TabLifecycle::*;
        if self == to {
            return true;
        }
        matches!(
            (self, to),
            (Unloaded, Loading)        // lazy activation
                | (Unloaded, Archived)     // archive a saved tab
                | (Loading, Active)
                | (Loading, Crashed)
                | (Loading, Discarding)    // abort a load by discarding
                | (Active, Background)     // user switched away
                | (Active, Loading)        // reload / navigate restart
                | (Active, Crashed)
                | (Background, Active)     // user switched back
                | (Background, Loading)    // reload in background
                | (Background, Sleeping)   // real engine suspension only
                | (Background, Discarding) // renderer destruction
                | (Background, Archived)
                | (Background, Crashed)
                | (Sleeping, Active)       // resume
                | (Sleeping, Loading)      // resume failed, restart
                | (Sleeping, Discarding)
                | (Sleeping, Archived)
                | (Discarding, Discarded)
                | (Discarding, Crashed)
                | (Discarded, Loading)     // lazy re-activation
                | (Discarded, Archived)
                | (Archived, Unloaded)     // un-archive back to saved metadata
                | (Crashed, Discarded)     // cleanup after crash
                | (Crashed, Loading)       // restart renderer
                | (Crashed, Unloaded) // drop to metadata-only
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleError {
    pub from: TabLifecycle,
    pub to: TabLifecycle,
}

impl fmt::Display for LifecycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid tab transition: {from:?} -> {to:?}",
            from = self.from,
            to = self.to
        )
    }
}
impl std::error::Error for LifecycleError {}

// ---------------------------------------------------------------- records

/// A tab as metadata plus (optionally) a live renderer handle.
/// Persist `TabRecord` without `renderer` — the handle is session-local.
#[derive(Clone, Debug)]
pub struct TabRecord {
    pub id: TabId,
    pub profile_id: ProfileId,
    pub space_id: SpaceId,
    pub url: String,
    pub original_pinned_url: Option<String>,
    pub title: String,
    pub state: TabLifecycle,
    pub renderer: Option<RendererHandle>,
    pub pinned: bool,
    /// Media muted by the user for this tab (applied to HTML media elements).
    pub muted: bool,
    /// Explicit user protection ("keep this tab alive"). Never auto-evicted.
    pub protected: bool,
    pub has_active_media: bool,
    pub has_download_or_upload: bool,
    /// Last user activity, caller-supplied logical seconds.
    pub last_activity_s: u64,
    /// Scroll position is saved only when the engine reliably reports it;
    /// `None` means "unknown — do not invent one".
    pub scroll_y: Option<f64>,
    /// Engine-reported renderer memory in MiB, only when the platform can
    /// attribute it reliably. `None` = unknown (shared processes make
    /// per-tab attribution approximate on every OS; see PERFORMANCE.md).
    pub estimated_renderer_mib: Option<u64>,
}

impl TabRecord {
    /// A saved tab: metadata only, no renderer. This is the default state
    /// for every tab restored from a session except the visible ones.
    pub fn new_saved(
        id: TabId,
        profile_id: ProfileId,
        space_id: SpaceId,
        url: impl Into<String>,
        last_activity_s: u64,
    ) -> Self {
        TabRecord {
            id,
            profile_id,
            space_id,
            url: url.into(),
            original_pinned_url: None,
            title: String::new(),
            state: TabLifecycle::Unloaded,
            renderer: None,
            pinned: false,
            muted: false,
            protected: false,
            has_active_media: false,
            has_download_or_upload: false,
            last_activity_s,
            scroll_y: None,
            estimated_renderer_mib: None,
        }
    }

    pub fn holds_renderer(&self) -> bool {
        self.renderer.is_some() || self.state.holds_renderer()
    }

    /// Attach a freshly created engine renderer and enter `Loading`.
    /// Valid from Unloaded/Discarded/Crashed/Archived(via Unloaded semantics
    /// handled by caller)/Sleeping-resume-failure paths defined in
    /// `TabLifecycle::can_transition_to`.
    pub fn attach_renderer(
        &mut self,
        handle: RendererHandle,
        now_s: u64,
    ) -> Result<(), LifecycleError> {
        self.transition_to(TabLifecycle::Loading)?;
        self.renderer = Some(handle);
        self.last_activity_s = now_s;
        Ok(())
    }

    pub fn mark_active(&mut self, now_s: u64) -> Result<(), LifecycleError> {
        self.transition_to(TabLifecycle::Active)?;
        self.last_activity_s = now_s;
        Ok(())
    }

    pub fn transition_to(&mut self, to: TabLifecycle) -> Result<(), LifecycleError> {
        if !self.state.can_transition_to(to) {
            return Err(LifecycleError {
                from: self.state,
                to,
            });
        }
        self.state = to;
        if !to.holds_renderer() {
            // Crashed/Unloaded/Discarded/Archived never keep a live handle.
            self.renderer = None;
        }
        Ok(())
    }

    /// Protection from automatic eviction beyond the active/visible rules.
    pub fn is_auto_evictable(&self) -> bool {
        !self.protected && !self.has_active_media && !self.has_download_or_upload
    }
}

// ---------------------------------------------------------------- profiles & spaces

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProfileKind {
    Personal,
    Work,
    Guest,
    Temporary,
    /// Ephemeral: non-persistent data store, discarded on close
    /// (mirrors Search's `nonPersistentDataStore` usage for private tabs).
    PrivateEphemeral,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    pub kind: ProfileKind,
}

#[derive(Clone, Debug)]
pub struct Space {
    pub id: SpaceId,
    pub profile_id: ProfileId,
    pub name: String,
}

// ---------------------------------------------------------------- memory management

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PerformanceMode {
    Eco,
    Balanced,
    Performance,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryBudget {
    pub mode: PerformanceMode,
    /// Soft cap on summed *known* renderer estimates (MiB). `None` disables
    /// the byte-based trigger; the count-based trigger always applies.
    pub soft_limit_mib: Option<u64>,
    /// Max background renderers kept alive before eviction starts.
    pub max_background_renderers: usize,
    /// Idle seconds in Background before a tab becomes evictable.
    pub sleep_after_s: u64,
    /// Idle seconds before a suspendable tab is discarded instead of slept
    /// (and before a non-suspendable tab's destruction is considered due).
    pub discard_after_s: u64,
}

/// Separate watermarks prevent a cache release from immediately re-enabling it.
pub fn keep_history_cache(total_mib: u64, available_mib: u64, enabled: bool) -> bool {
    let low = (total_mib / 8).clamp(512, 2048);
    if enabled {
        available_mib > low
    } else {
        available_mib >= low + low / 2
    }
}

impl MemoryBudget {
    /// Keep one warm background slot and allow a minute for quick tab switches.
    pub fn under_pressure(&self) -> Self {
        Self {
            max_background_renderers: self.max_background_renderers.min(1),
            discard_after_s: self.discard_after_s.min(60),
            sleep_after_s: self.sleep_after_s.min(60),
            ..self.clone()
        }
    }

    /// Explicit saver keeps the same grace period but reserves no warm slot.
    pub fn always_save(&self) -> Self {
        Self {
            max_background_renderers: 0,
            ..self.under_pressure()
        }
    }

    /// Initial tiers from MASTER_PROMPT §10, refined by mode.
    /// RAM alone never kills workloads: this only *permits* eviction
    /// planning, and protected/active/visible tabs are always excluded.
    pub fn for_system(total_ram_mib: u64, mode: PerformanceMode) -> Self {
        let (max_bg, sleep_after, discard_after) = if total_ram_mib < 6 * 1024 {
            (2usize, 300u64, 1_800u64) // ~4 GB class: conservative
        } else if total_ram_mib < 12 * 1024 {
            (4, 600, 3_600) // ~8 GB class: balanced
        } else if total_ram_mib < 24 * 1024 {
            (8, 900, 7_200) // ~16 GB class
        } else {
            (16, 1_800, 14_400) // 32 GB+
        };

        let (max_bg, sleep_after, discard_after, soft_div) = match mode {
            PerformanceMode::Eco => (max_bg / 2, sleep_after / 2, discard_after / 2, 8),
            PerformanceMode::Balanced | PerformanceMode::Custom => {
                (max_bg, sleep_after, discard_after, 4)
            }
            PerformanceMode::Performance => (max_bg * 2, sleep_after * 2, discard_after * 2, 2),
        };

        MemoryBudget {
            mode,
            soft_limit_mib: Some(total_ram_mib / soft_div),
            max_background_renderers: max_bg.max(1),
            sleep_after_s: sleep_after,
            discard_after_s: discard_after,
        }
    }

    pub fn custom(
        soft_limit_mib: Option<u64>,
        max_background_renderers: usize,
        sleep_after_s: u64,
        discard_after_s: u64,
    ) -> Self {
        MemoryBudget {
            mode: PerformanceMode::Custom,
            soft_limit_mib,
            max_background_renderers,
            sleep_after_s,
            discard_after_s,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EvictionAction {
    /// Real engine suspension (only emitted when `can_suspend == true`).
    Sleep(TabId),
    /// Destroy the renderer; metadata survives, in-memory page state is lost.
    Discard(TabId),
}

/// Plan evictions. Pure function: no mutation, no IO, no clock reads.
///
/// Rules:
/// - Only `Background` tabs are candidates (Active tab and split-view
///   panels are excluded by caller via `visible_tab_ids` + `active_tab`).
/// - Protected/media/download/upload tabs are never planned.
/// - Hysteresis: if background renderer count and known-estimate total are
///   both at/under budget, the plan is empty — no churn near the limit.
/// - Eviction order is least-recently-used first; eviction stops as soon
///   as the plan brings the working set back under budget.
/// - Pinned tabs may be slept but are never automatically discarded.
/// - When `can_suspend == false`, eviction means Discard (the macOS/Linux
///   path: destroy + lazy recreate). It is never reported as Sleep.
pub fn plan_eviction(
    tabs: &[TabRecord],
    now_s: u64,
    active_tab: TabId,
    visible_tab_ids: &[TabId],
    budget: &MemoryBudget,
    can_suspend: bool,
) -> Vec<EvictionAction> {
    let live_background = tabs.iter().filter(|t| t.state == TabLifecycle::Background);
    let mut remaining_bg = live_background.clone().count();
    let mut remaining_mib: u64 = if budget.soft_limit_mib.is_some() {
        tabs.iter()
            .filter(|t| t.state.holds_renderer())
            .filter_map(|t| t.estimated_renderer_mib)
            .sum()
    } else {
        0
    };
    let limit_mib = budget.soft_limit_mib.unwrap_or(u64::MAX);
    if remaining_bg <= budget.max_background_renderers && remaining_mib <= limit_mib {
        return Vec::new();
    }

    let idle_limit = if can_suspend {
        budget.sleep_after_s
    } else {
        budget.discard_after_s
    };

    let mut candidates: Vec<&TabRecord> = live_background
        .filter(|t| t.id != active_tab && !visible_tab_ids.contains(&t.id))
        .filter(|t| t.is_auto_evictable())
        .filter(|t| now_s.saturating_sub(t.last_activity_s) >= idle_limit)
        .collect();
    // Least recently used first.
    candidates.sort_by_key(|t| t.last_activity_s);

    let mut plan = Vec::new();
    for tab in candidates {
        if remaining_bg <= budget.max_background_renderers && remaining_mib <= limit_mib {
            break;
        }
        let idle = now_s.saturating_sub(tab.last_activity_s);
        let action = if tab.pinned {
            // Pinned: sleep only, and only if suspension is real.
            if !can_suspend {
                continue;
            }
            EvictionAction::Sleep(tab.id)
        } else if can_suspend && idle < budget.discard_after_s {
            EvictionAction::Sleep(tab.id)
        } else {
            EvictionAction::Discard(tab.id)
        };
        if let Some(mib) = tab.estimated_renderer_mib {
            remaining_mib = remaining_mib.saturating_sub(mib);
        }
        // Both Sleeping and Discarded leave the Background count.
        remaining_bg -= 1;
        plan.push(action);
    }
    plan
}

/// Apply a plan produced by `plan_eviction`. Transitions go through the
/// state machine, so an invalid plan entry surfaces as an error instead
/// of silently corrupting state. Discard routes Background -> Discarding
/// -> Discarded and drops the renderer handle.
pub fn apply_eviction(
    tabs: &mut [TabRecord],
    plan: &[EvictionAction],
) -> Result<(), LifecycleError> {
    for action in plan {
        let id = match *action {
            EvictionAction::Sleep(id) | EvictionAction::Discard(id) => id,
        };
        let Some(tab) = tabs.iter_mut().find(|t| t.id == id) else {
            continue;
        };
        // Work may have started or the user may have pinned the tab since planning.
        if !tab.is_auto_evictable() {
            continue;
        }
        match action {
            EvictionAction::Sleep(_) => tab.transition_to(TabLifecycle::Sleeping)?,
            EvictionAction::Discard(_) if tab.pinned => continue,
            EvictionAction::Discard(_) => {
                tab.transition_to(TabLifecycle::Discarding)?;
                tab.transition_to(TabLifecycle::Discarded)?;
            }
        }
    }
    Ok(())
}

/// Session restore rule (MASTER_PROMPT §10 "Lazy Tab Creation"):
/// every restored tab stays metadata-only except the active tab (and any
/// explicitly visible split-view panels), which the caller then attaches
/// real renderers to. Returns the ids that need a renderer now.
pub fn restore_session(
    tabs: &mut [TabRecord],
    active_tab: TabId,
    visible_tab_ids: &[TabId],
) -> Vec<TabId> {
    let mut needs_renderer = Vec::new();
    for tab in tabs.iter_mut() {
        tab.renderer = None;
        tab.state = TabLifecycle::Unloaded;
        if tab.id == active_tab || visible_tab_ids.contains(&tab.id) {
            needs_renderer.push(tab.id);
        }
    }
    needs_renderer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(id: u64, last_activity_s: u64) -> TabRecord {
        TabRecord::new_saved(
            TabId(id),
            ProfileId(1),
            SpaceId(1),
            "https://example.org/",
            last_activity_s,
        )
    }

    fn background(id: u64, last_activity_s: u64) -> TabRecord {
        let mut t = saved(id, last_activity_s);
        t.attach_renderer(RendererHandle(id), last_activity_s)
            .unwrap();
        t.mark_active(last_activity_s).unwrap();
        t.transition_to(TabLifecycle::Background).unwrap();
        t
    }

    #[test]
    fn lifecycle_edges() {
        assert!(TabLifecycle::Unloaded.can_transition_to(TabLifecycle::Loading));
        assert!(TabLifecycle::Background.can_transition_to(TabLifecycle::Sleeping));
        assert!(TabLifecycle::Sleeping.can_transition_to(TabLifecycle::Active));
        assert!(TabLifecycle::Discarded.can_transition_to(TabLifecycle::Loading));
        assert!(TabLifecycle::Crashed.can_transition_to(TabLifecycle::Loading));
        // Direct jumps that would skip renderer creation are forbidden.
        assert!(!TabLifecycle::Unloaded.can_transition_to(TabLifecycle::Active));
        assert!(!TabLifecycle::Archived.can_transition_to(TabLifecycle::Active));
        assert!(!TabLifecycle::Discarded.can_transition_to(TabLifecycle::Sleeping));
    }

    #[test]
    fn discard_drops_renderer() {
        let mut t = background(7, 100);
        assert!(t.holds_renderer());
        t.transition_to(TabLifecycle::Discarding).unwrap();
        t.transition_to(TabLifecycle::Discarded).unwrap();
        assert_eq!(t.renderer, None);
        assert!(!t.holds_renderer());
    }

    #[test]
    fn restoring_100_tabs_creates_one_renderer_slot() {
        let mut tabs: Vec<TabRecord> = (0..100).map(|i| saved(i, 0)).collect();
        let needs = restore_session(&mut tabs, TabId(0), &[]);
        assert_eq!(needs, vec![TabId(0)]);
        assert!(tabs.iter().all(|t| t.renderer.is_none()));
    }

    #[test]
    fn history_cache_recovers_only_after_pressure_subsides() {
        assert!(!keep_history_cache(8192, 1024, true));
        assert!(!keep_history_cache(8192, 1200, false));
        assert!(keep_history_cache(8192, 1200, true));
        assert!(keep_history_cache(8192, 1536, false));
        assert!(keep_history_cache(65536, 4096, true));
        assert!(!keep_history_cache(4096, 500, true));
    }

    #[test]
    fn saver_keeps_recent_tab_and_never_reclaims_protected_work() {
        let mut tabs: Vec<_> = (1..=8).map(|i| background(i, i)).collect();
        tabs[0].has_active_media = true;
        tabs[1].pinned = true;
        tabs[2].has_download_or_upload = true;
        tabs[3].protected = true;
        let budget = MemoryBudget::for_system(8192, PerformanceMode::Balanced).under_pressure();
        assert!(plan_eviction(&tabs, 65, TabId(8), &[TabId(5)], &budget, false).is_empty());
        assert_eq!(
            plan_eviction(&tabs, 66, TabId(8), &[TabId(5)], &budget, false),
            [EvictionAction::Discard(TabId(6))]
        );
        assert!(plan_eviction(&[background(1, 0)], 600, TabId(2), &[], &budget, false).is_empty());
    }

    #[test]
    fn explicit_saver_reclaims_last_idle_tab_but_never_visible_work() {
        let saver = MemoryBudget::for_system(8192, PerformanceMode::Balanced).always_save();
        let mut tabs = [background(1, 10), background(2, 0), background(3, 0)];
        let plan = |tabs: &[TabRecord], now| {
            plan_eviction(tabs, now, TabId(2), &[TabId(3)], &saver, false)
        };
        assert!(plan(&tabs, 69).is_empty());
        assert_eq!(plan(&tabs, 70), [EvictionAction::Discard(TabId(1))]);
        tabs[0].has_active_media = true;
        assert!(plan(&tabs, 71).is_empty());
    }

    #[test]
    fn budget_tiers_by_ram() {
        let b4 = MemoryBudget::for_system(4 * 1024, PerformanceMode::Balanced);
        let b8 = MemoryBudget::for_system(8 * 1024, PerformanceMode::Balanced);
        let b32 = MemoryBudget::for_system(32 * 1024, PerformanceMode::Balanced);
        assert!(b4.max_background_renderers < b8.max_background_renderers);
        assert!(b8.max_background_renderers < b32.max_background_renderers);
        let eco = MemoryBudget::for_system(8 * 1024, PerformanceMode::Eco);
        assert!(eco.max_background_renderers <= b8.max_background_renderers);
    }

    #[test]
    fn no_eviction_when_under_budget() {
        let tabs = vec![background(1, 0), background(2, 0)];
        let budget = MemoryBudget::custom(None, 4, 60, 3600);
        let plan = plan_eviction(&tabs, 10_000, TabId(99), &[], &budget, true);
        assert!(plan.is_empty());
    }

    #[test]
    fn eviction_is_lru_and_respects_protection() {
        let mut media = background(3, 0);
        media.has_active_media = true;
        let mut tabs = vec![
            background(1, 100), // LRU among evictable
            background(2, 500),
            media,
            background(0, 900), // active tab (excluded)
        ];
        let budget = MemoryBudget::custom(None, 1, 60, 3600);
        let plan = plan_eviction(&tabs, 10_000, TabId(0), &[], &budget, false);
        // can_suspend=false => Discard only; media tab never planned.
        assert_eq!(
            plan,
            vec![
                EvictionAction::Discard(TabId(1)),
                EvictionAction::Discard(TabId(2))
            ]
        );
        apply_eviction(&mut tabs, &plan).unwrap();
        assert_eq!(tabs[0].state, TabLifecycle::Discarded);
        assert_eq!(tabs[0].renderer, None);
    }

    #[test]
    fn engines_without_suspend_wait_for_the_discard_threshold() {
        let tabs = [background(1, 10)];
        let budget = MemoryBudget::custom(None, 0, 60, 120);
        assert!(plan_eviction(&tabs, 129, TabId(0), &[], &budget, false).is_empty());
        assert_eq!(
            plan_eviction(&tabs, 130, TabId(0), &[], &budget, false),
            [EvictionAction::Discard(TabId(1))]
        );
        assert_eq!(
            plan_eviction(&tabs, 129, TabId(0), &[], &budget, true),
            [EvictionAction::Sleep(TabId(1))]
        );
    }

    #[test]
    fn pinned_tab_sleeps_but_never_discards() {
        let mut pinned = background(1, 0);
        pinned.pinned = true;
        let tabs = vec![pinned, background(0, 0)];
        let budget = MemoryBudget::custom(None, 0, 60, 120);
        // idle >> discard_after: a non-pinned tab would be discarded.
        let plan = plan_eviction(&tabs, 100_000, TabId(0), &[], &budget, true);
        assert_eq!(plan, vec![EvictionAction::Sleep(TabId(1))]);
        // Without real suspension, pinned tab is skipped entirely.
        let plan = plan_eviction(&tabs, 100_000, TabId(0), &[], &budget, false);
        assert!(plan.is_empty());
    }

    #[test]
    fn sleeping_oldest_tab_avoids_unnecessary_discard() {
        let mut tabs = [background(1, 0), background(2, 1)];
        tabs[0].pinned = true;
        let budget = MemoryBudget::custom(None, 1, 60, 120);
        let plan = plan_eviction(&tabs, 300, TabId(3), &[], &budget, true);
        assert_eq!(plan, [EvictionAction::Sleep(TabId(1))]);
    }

    #[test]
    fn stale_plan_preserves_new_download_and_pin() {
        let mut tabs = [background(1, 0), background(2, 1), background(3, 2)];
        let budget = MemoryBudget::custom(None, 0, 60, 120);
        let plan = plan_eviction(&tabs, 300, TabId(4), &[], &budget, false);
        tabs[0].has_download_or_upload = true;
        tabs[1].pinned = true;
        apply_eviction(&mut tabs, &plan).unwrap();
        assert_eq!(tabs[0].renderer, Some(RendererHandle(1)));
        assert_eq!(tabs[1].renderer, Some(RendererHandle(2)));
        assert_eq!(tabs[2].state, TabLifecycle::Discarded);
    }

    #[test]
    fn recently_used_tab_is_not_evicted() {
        let tabs = vec![background(1, 9_990), background(0, 0)];
        let budget = MemoryBudget::custom(None, 0, 600, 3600);
        let plan = plan_eviction(&tabs, 10_000, TabId(0), &[], &budget, true);
        assert!(
            plan.is_empty(),
            "idle 10s < sleep_after 600s: hysteresis/cooldown"
        );
    }
}
