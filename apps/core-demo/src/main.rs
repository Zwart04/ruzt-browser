//! core-demo: headless proof of the two core behaviours that make this
//! browser lightweight (informed by Search.dmg, see docs/REFERENCE_ANALYSIS.md):
//! 1. Restoring a large session creates renderers only for visible tabs.
//! 2. Under memory pressure the manager discards/sleeps LRU background
//!    renderers, never protected/active/visible ones.

use browser_core::*;
use engine_api::{EngineBackend, Platform, UnavailableEngine};

fn main() {
    println!("== 1. Lazy session restore: 100 saved tabs ==");
    let mut tabs: Vec<TabRecord> = (0..100)
        .map(|i| {
            TabRecord::new_saved(
                TabId(i),
                ProfileId(1),
                SpaceId(1),
                format!("https://example.org/page-{i}"),
                0,
            )
        })
        .collect();

    let needs = restore_session(&mut tabs, TabId(0), &[]);
    println!(
        "tabs needing a renderer now: {:?} (expected exactly [0])",
        needs
    );
    assert_eq!(needs, vec![TabId(0)]);
    assert!(tabs.iter().all(|t| t.renderer.is_none()));

    // Activate tab 0 for real.
    tabs[0].attach_renderer(RendererHandle(1000), 0).unwrap();
    tabs[0].mark_active(0).unwrap();

    println!("\n== 2. Simulate browsing: open 5 more tabs, leave them in background ==");
    for i in 1..=5u64 {
        let t = &mut tabs[i as usize];
        t.attach_renderer(RendererHandle(1000 + i), i * 100)
            .unwrap();
        t.mark_active(i * 100).unwrap();
        t.transition_to(TabLifecycle::Background).unwrap();
        t.last_activity_s = i * 100; // browsed at t=100,200,...
    }
    // Tab 3 is playing media -> protected from automatic eviction.
    tabs[3].has_active_media = true;
    // Tab 4 is pinned -> may sleep, never auto-discard.
    tabs[4].pinned = true;

    let live = tabs.iter().filter(|t| t.holds_renderer()).count();
    println!("live renderers now: {live} (active tab 0 + background 1..5)");

    println!("\n== 3. Memory pressure on an 8 GB system (Balanced), no real suspension ==");
    // can_suspend=false mirrors WKWebView/WebKitGTK/Android WebView:
    // eviction = destroy renderer + lazy recreate (never called "sleep").
    let budget = MemoryBudget::for_system(8 * 1024, PerformanceMode::Balanced);
    println!(
        "budget: max_background={} sleep_after={}s discard_after={}s soft_limit={:?}MiB",
        budget.max_background_renderers,
        budget.sleep_after_s,
        budget.discard_after_s,
        budget.soft_limit_mib
    );
    let now = 100_000;
    let plan = plan_eviction(&tabs, now, TabId(0), &[], &budget, false);
    for a in &plan {
        println!("  plan: {a:?}");
    }
    assert!(
        !plan
            .iter()
            .any(|a| matches!(a, EvictionAction::Discard(id) if *id == TabId(3))),
        "media tab must never be auto-discarded"
    );
    assert!(!plan.iter().any(|a| matches!(a, EvictionAction::Sleep(id) | EvictionAction::Discard(id) if *id == TabId(0))),
        "active tab must never be evicted");
    assert!(
        !plan
            .iter()
            .any(|a| matches!(a, EvictionAction::Discard(id) if *id == TabId(4))),
        "pinned tab must never be auto-discarded"
    );

    apply_eviction(&mut tabs, &plan).unwrap();
    let live_after = tabs.iter().filter(|t| t.holds_renderer()).count();
    let discarded = tabs
        .iter()
        .filter(|t| t.state == TabLifecycle::Discarded)
        .count();
    println!(
        "after eviction: live renderers={live_after}, discarded metadata-only tabs={discarded}"
    );
    println!(
        "metadata is preserved for every tab: {} tabs, urls intact = {}",
        tabs.len(),
        tabs.iter()
            .all(|t| t.url.starts_with("https://example.org/"))
    );

    println!("\n== 4. Engine capability honesty (no engine linked in this binary) ==");
    let mut engine = UnavailableEngine::new(Platform::Linux, "core-demo (no engine)");
    match engine.create_view("profile-1") {
        Ok(_) => println!("UNEXPECTED: fake success"),
        Err(e) => println!("create_view correctly refused: {e}"),
    }

    println!("\nOK: lazy restore + adaptive eviction behave as designed.");
}
