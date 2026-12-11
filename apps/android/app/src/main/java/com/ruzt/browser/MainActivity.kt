package com.ruzt.browser

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.graphics.Color
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import java.net.URLEncoder

/**
 * Ruzt Android shell — deliberately simple, like the Search reference:
 * system WebView (the OS-provided Chromium-based engine; nothing bundled),
 * one compact address row, tab chips on top.
 *
 * Tab/memory policy mirrors the desktop build and `browser-core`:
 * - a tab record (url/title) survives even when its WebView is destroyed;
 * - a periodic pass destroys least-recently-used background WebViews when
 *   their count exceeds the Rust-computed budget;
 * - switching to a destroyed tab recreates its WebView from the record.
 */
class MainActivity : Activity() {

    private data class Tab(
        val id: Int,
        var url: String,
        var title: String,
        var webView: WebView? = null,
        var lastUsedMs: Long = System.currentTimeMillis(),
    )

    private val tabs = mutableListOf<Tab>()
    private var activeId: Int = -1
    private var nextId = 1

    private lateinit var tabStrip: LinearLayout
    private lateinit var container: FrameLayout
    private lateinit var addressInput: EditText
    private lateinit var progress: ProgressBar

    private var maxBackgroundRenderers: Int = 4
    private val handler = Handler(Looper.getMainLooper())

    private val memoryPass = object : Runnable {
        override fun run() {
            reclaimBackgroundTabs()
            handler.postDelayed(this, 30_000)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val ramMiB = totalRamMiB()
        maxBackgroundRenderers = Native.budgetOrDefault(ramMiB)
        Log.i(
            TAG,
            "Rust memory budget: maxBackground=${maxBackgroundRenderers} " +
                "sleepAfter=${Native.sleepAfterOrDefault(ramMiB)}s nativeLoaded=${Native.available}"
        )
        buildUi()
        openTab(HOME_URL)
        handler.postDelayed(memoryPass, 30_000)
    }

    override fun onDestroy() {
        handler.removeCallbacks(memoryPass)
        tabs.forEach { it.webView?.destroy() }
        super.onDestroy()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        val wv = activeTab()?.webView
        if (wv != null && wv.canGoBack()) wv.goBack() else super.onBackPressed()
    }

    // ------------------------------------------------------------- UI

    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        // Tab strip
        tabStrip = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val scroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(tabStrip)
        }
        root.addView(scroll)

        // Address row: back / forward / reload / input / go
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val back = navButton("‹") { activeTab()?.webView?.takeIf { it.canGoBack() }?.goBack() }
        val fwd = navButton("›") { activeTab()?.webView?.takeIf { it.canGoForward() }?.goForward() }
        val reload = navButton("↻") { activeTab()?.webView?.reload() }
        addressInput = EditText(this).apply {
            hint = "Search or enter address"
            isSingleLine = true
            setSelectAllOnFocus(true)
            imeOptions = EditorInfo.IME_ACTION_GO
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_GO) {
                    navigateTo(text.toString())
                    true
                } else false
            }
        }
        val go = navButton("→") { navigateTo(addressInput.text.toString()) }
        row.addView(back); row.addView(fwd); row.addView(reload); row.addView(addressInput); row.addView(go)
        root.addView(row)

        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            visibility = View.GONE
        }
        root.addView(progress)

        container = FrameLayout(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f
            )
        }
        root.addView(container)

        // Edge-to-edge (targetSdk 35): keep the tab strip below the status
        // bar instead of drawing underneath the clock/icons.
        val statusBarH = resources.getDimensionPixelSize(
            resources.getIdentifier("status_bar_height", "dimen", "android")
        ).coerceAtLeast(0)
        val navBarH = resources.getDimensionPixelSize(
            resources.getIdentifier("navigation_bar_height", "dimen", "android")
        ).coerceAtLeast(0)
        root.setPadding(0, statusBarH, 0, navBarH)

        setContentView(root)
    }

    private fun navButton(label: String, onClick: () -> Unit): TextView =
        TextView(this).apply {
            text = label
            textSize = 20f
            gravity = Gravity.CENTER
            setTextColor(Color.BLACK)
            setPadding(28, 16, 28, 16)
            setOnClickListener { onClick() }
        }

    private fun refreshTabStrip() {
        tabStrip.removeAllViews()
        for (tab in tabs) {
            val chip = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(28, 14, 28, 14)
                background = if (tab.id == activeId)
                    android.graphics.drawable.ColorDrawable(Color.rgb(220, 230, 255))
                else null
            }
            val titleView = TextView(this).apply {
                text = tab.title.ifBlank { tab.url }
                maxLines = 1
                setSingleLine(true)
                textSize = 13f
            }
            titleView.setOnClickListener { switchTo(tab.id) }
            val close = TextView(this).apply {
                text = " ×"
                textSize = 16f
            }
            close.setOnClickListener { closeTab(tab.id) }
            chip.addView(titleView)
            chip.addView(close)
            tabStrip.addView(chip)
        }
        val newTab = TextView(this).apply {
            text = " +"
            textSize = 18f
            setPadding(28, 14, 28, 14)
        }
        newTab.setOnClickListener { openTab(HOME_URL) }
        tabStrip.addView(newTab)
    }

    // ------------------------------------------------------------- tabs

    private fun activeTab(): Tab? = tabs.firstOrNull { it.id == activeId }

    private fun openTab(url: String) {
        // Background current tab's view (keep it alive until memory pass).
        activeTab()?.webView?.visibility = View.GONE
        val tab = Tab(id = nextId++, url = url, title = url)
        tabs.add(tab)
        activeId = tab.id
        attachWebView(tab, url)
        refreshTabStrip()
    }

    private fun switchTo(id: Int) {
        val target = tabs.firstOrNull { it.id == id } ?: return
        if (id == activeId) return
        activeTab()?.webView?.visibility = View.GONE
        activeId = id
        target.lastUsedMs = System.currentTimeMillis()
        if (target.webView == null) {
            attachWebView(target, target.url) // lazy recreation after reclaim
        } else {
            target.webView?.visibility = View.VISIBLE
            addressInput.setText(target.url)
        }
        refreshTabStrip()
    }

    private fun closeTab(id: Int) {
        val idx = tabs.indexOfFirst { it.id == id }
        if (idx < 0) return
        val removed = tabs.removeAt(idx)
        removed.webView?.let { container.removeView(it); it.destroy() }
        if (tabs.isEmpty()) {
            activeId = -1
            openTab(HOME_URL)
            return
        }
        if (activeId == id) {
            activeId = -1
            switchTo(tabs.last().id)
        }
        refreshTabStrip()
    }

    private fun attachWebView(tab: Tab, url: String) {
        val wv = WebView(this).apply {
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
            )
            settings.apply {
                javaScriptEnabled = true
                domStorageEnabled = true
                builtInZoomControls = true
                displayZoomControls = false
                mediaPlaybackRequiresUserGesture = false
                setSupportMultipleWindows(false)
            }
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                    tab.url = request.url.toString()
                    if (tab.id == activeId) addressInput.setText(tab.url)
                    tab.lastUsedMs = System.currentTimeMillis()
                    return false
                }

                @Deprecated("Deprecated in Java")
                override fun shouldOverrideUrlLoading(view: WebView, url: String?): Boolean {
                    if (url != null) {
                        tab.url = url
                        if (tab.id == activeId) addressInput.setText(url)
                    }
                    tab.lastUsedMs = System.currentTimeMillis()
                    return false
                }
            }
            webChromeClient = object : WebChromeClient() {
                override fun onProgressChanged(view: WebView, newProgress: Int) {
                    val bar = this@MainActivity.progress
                    bar.progress = newProgress
                    bar.visibility = if (newProgress in 1..99) View.VISIBLE else View.GONE
                }

                override fun onReceivedTitle(view: WebView, title: String?) {
                    tab.title = title ?: tab.url
                    if (tab.id == activeId) refreshTabStrip()
                }
            }
            loadUrl(url)
        }
        tab.webView = wv
        tab.lastUsedMs = System.currentTimeMillis()
        container.addView(wv)
        addressInput.setText(url)
    }

    /** Destroy LRU background WebViews beyond the Rust budget. Metadata survives. */
    private fun reclaimBackgroundTabs() {
        val background = tabs.filter { it.id != activeId && it.webView != null }
        val excess = background.size - maxBackgroundRenderers
        if (excess <= 0) return
        background.sortedBy { it.lastUsedMs }.take(excess).forEach { tab ->
            tab.webView?.let {
                container.removeView(it)
                it.destroy()
            }
            tab.webView = null
            Log.i(TAG, "reclaimed tab ${tab.id} (budget=$maxBackgroundRenderers, url=${tab.url})")
        }
    }

    // ------------------------------------------------------------- nav

    private fun navigateTo(input: String) {
        val url = normalize(input)
        val tab = activeTab() ?: run { openTab(url); return }
        tab.url = url
        tab.lastUsedMs = System.currentTimeMillis()
        if (tab.webView == null) attachWebView(tab, url) else tab.webView?.loadUrl(url)
    }

    private fun normalize(input: String): String {
        val t = input.trim()
        if (t.isEmpty()) return HOME_URL
        if (t.contains("://")) return t
        val looksLikeHost = !t.contains(' ') && t.contains('.')
        return if (looksLikeHost) "https://$t"
        else "https://duckduckgo.com/?q=${URLEncoder.encode(t, "UTF-8")}"
    }

    private fun totalRamMiB(): Long {
        val mi = ActivityManager.MemoryInfo()
        (getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).getMemoryInfo(mi)
        return mi.totalMem / (1024 * 1024)
    }

    companion object {
        private const val TAG = "Ruzt"
        private const val HOME_URL = "https://duckduckgo.com/"
    }
}
