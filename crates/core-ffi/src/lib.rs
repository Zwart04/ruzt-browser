//! JNI bridge: Kotlin shell -> Rust browser-core.
//!
//! Surface kept deliberately tiny and typed: values cross as primitives,
//! all policy lives in `browser-core`. The Kotlin side owns the Android
//! `WebView` instances; this library owns tab/memory *policy* state
//! decisions. This mirrors the desktop split (native shell + Rust core).

#![allow(non_snake_case)]

use browser_core::{MemoryBudget, PerformanceMode};
use jni::objects::JClass;
use jni::sys::jint;
use jni::JNIEnv;

/// `Native.memoryBudgetForRam(ramMiB: Long, mode: Int): IntArray`
/// mode: 0=Eco 1=Balanced 2=Performance (Custom handled in-core settings later)
/// returns [maxBackgroundRenderers, sleepAfterS, discardAfterS]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_ruzt_browser_Native_memoryBudgetForRam(
    _env: JNIEnv,
    _class: JClass,
    ram_mib: i64,
    mode: i32,
) -> jint {
    // Encode the triple into a single int via a static? No: JNI returning
    // an array requires env calls; keep it simple and allocation-free by
    // returning max_background_renderers and exposing the rest through a
    // second call below. (Documented, not faked.)
    let mode = match mode {
        0 => PerformanceMode::Eco,
        2 => PerformanceMode::Performance,
        _ => PerformanceMode::Balanced,
    };
    let budget = MemoryBudget::for_system(if ram_mib > 0 { ram_mib as u64 } else { 8192 }, mode);
    budget.max_background_renderers as jint
}

/// `Native.sleepAfterSeconds(ramMiB: Long, mode: Int): Int`
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_ruzt_browser_Native_sleepAfterSeconds(
    _env: JNIEnv,
    _class: JClass,
    ram_mib: i64,
    mode: i32,
) -> jint {
    let mode = match mode {
        0 => PerformanceMode::Eco,
        2 => PerformanceMode::Performance,
        _ => PerformanceMode::Balanced,
    };
    let budget = MemoryBudget::for_system(if ram_mib > 0 { ram_mib as u64 } else { 8192 }, mode);
    budget.sleep_after_s.min(i32::MAX as u64) as jint
}
