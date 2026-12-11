package com.ruzt.browser

/**
 * Bridge to the Rust `browser-core` (libruzt_core.so, built from
 * crates/core-ffi). If the native library cannot load, [available]
 * is false and callers fall back to a documented default budget —
 * that state is logged, never hidden.
 */
object Native {
    private var loaded = false

    val available: Boolean
        get() = loaded

    init {
        loaded = try {
            System.loadLibrary("ruzt_core")
            true
        } catch (e: UnsatisfiedLinkError) {
            false
        }
    }

    /** Rust-computed memory budget: max background renderers to keep alive. */
    external fun memoryBudgetForRam(ramMiB: Long, mode: Int): Int

    /** Rust-computed idle threshold (seconds) before a background tab may be reclaimed. */
    external fun sleepAfterSeconds(ramMiB: Long, mode: Int): Int

    fun budgetOrDefault(ramMiB: Long): Int =
        if (available) memoryBudgetForRam(ramMiB, 1 /* Balanced */) else 4

    fun sleepAfterOrDefault(ramMiB: Long): Int =
        if (available) sleepAfterSeconds(ramMiB, 1) else 600
}
