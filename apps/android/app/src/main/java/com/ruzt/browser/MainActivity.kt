package com.ruzt.browser

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.text.InputType
import android.text.TextUtils
import android.view.WindowInsets
import android.webkit.RenderProcessGoneDetail
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.WebChromeClient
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
 * - opening or restoring tabs destroys least-recently-used background WebViews when
 *   their count exceeds the Rust-computed budget;
 * - switching to a destroyed tab recreates its WebView from the record.
 */
class MainActivity : Activity() {

    private data class Tab(
        val id: Int,
        var url: String,
        var title: String,
        var webView: WebView? = null,
        var lastUsedMs: Long = SystemClock.elapsedRealtime(),
    )

    private val tabs = mutableListOf<Tab>()
    private var activeId: Int = -1
    private var nextId = 1

    private lateinit var tabStrip: LinearLayout
    private lateinit var tabScroll: HorizontalScrollView
    private val prefs by lazy { getSharedPreferences("browser", MODE_PRIVATE) }
    private val providers = linkedMapOf(
        "Google" to "https://www.google.com/search?q=",
        "DuckDuckGo" to "https://duckduckgo.com/?q=",
        "Bing" to "https://www.bing.com/search?q=",
    )
    private val provider get() = prefs.getString("provider", "Google") ?: "Google"
    private val homeUrl get() = Uri.parse(providers[provider] ?: providers.getValue("Google"))
        .buildUpon().clearQuery().path("/").build().toString()
    private lateinit var container: FrameLayout
    private lateinit var addressInput: EditText
    private lateinit var progress: ProgressBar
    private var nightMode = 0

    private var maxBackgroundRenderers: Int = 4

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val ramMiB = totalRamMiB()
        maxBackgroundRenderers = Native.budgetOrDefault(ramMiB)
        Log.i(
            TAG,
            "Rust memory budget: maxBackground=${maxBackgroundRenderers} " +
                "sleepAfter=${Native.sleepAfterOrDefault(ramMiB)}s nativeLoaded=${Native.available}"
        )
        nightMode = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        buildUi()
        val saved = savedInstanceState?.getStringArrayList("tabs").orEmpty()
        if (savedInstanceState == null || saved.isEmpty()) {
            openTab(homeUrl)
            return
        }
        val titles = savedInstanceState.getStringArrayList("titles")
        saved.forEachIndexed { index, url ->
            tabs.add(Tab(nextId++, url, titles?.getOrNull(index) ?: url))
        }
        switchTo(tabs[savedInstanceState.getInt("active").coerceIn(tabs.indices)].id)
        savedInstanceState.getString("draft")?.let {
            addressInput.requestFocus()
            addressInput.setText(it)
            addressInput.setSelection(it.length)
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        // Keep the active URL first in the parcel budget, never a whole WebView or its form data.
        val active = activeTab() ?: return
        val saved = arrayListOf(active)
        var remaining = 96_000 - active.url.length
        if (remaining < 0) return
        for (tab in tabs) {
            if (tab === active || tab.url.length + 180 > remaining) continue
            remaining -= tab.url.length + 180
            saved.add(tab)
        }
        saved.sortBy { it.id }
        outState.putStringArrayList("tabs", ArrayList(saved.map { it.url }))
        outState.putStringArrayList("titles", ArrayList(saved.map { it.title.take(160) }))
        outState.putInt("active", saved.indexOf(active))
        if (addressInput.hasFocus()) outState.putString("draft", addressInput.text.toString().take(8192))
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val mode = newConfig.uiMode and Configuration.UI_MODE_NIGHT_MASK
        if (nightMode == mode) return
        nightMode = mode
        val editing = addressInput.hasFocus()
        val text = addressInput.text.toString()
        val start = addressInput.selectionStart
        val end = addressInput.selectionEnd
        // Rebuild only the themed controls. Keep WebViews, page state and history.
        (container.parent as ViewGroup).removeView(container)
        theme.applyStyle(R.style.RuztTheme, true)
        if (Build.VERSION.SDK_INT >= 30) {
            val light = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            window.insetsController?.setSystemBarsAppearance(
                if (mode == Configuration.UI_MODE_NIGHT_YES) 0 else light, light
            )
        }
        buildUi()
        refreshTabStrip()
        addressInput.setText(text)
        if (editing) {
            addressInput.requestFocus()
            if (start >= 0 && end >= 0) addressInput.setSelection(start, end)
        } else {
            activeTab()?.webView?.requestFocus()
        }
    }

    override fun onDestroy() {
        container.removeAllViews()
        tabs.forEach { it.webView?.destroy() }
        tabs.clear()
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
            setBackgroundColor(getColor(R.color.browser_surface))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        // Tab strip
        tabStrip = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        tabScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(tabStrip)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        root.addView(LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(tabScroll)
            addView(navButton("+", "New tab") { openTab(homeUrl) })
            addView(navButton("⋮", "Settings", ::showMenu))
        })

        // Address row: back / forward / reload / input / go
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val back = navButton("‹", "Back") { activeTab()?.webView?.takeIf { it.canGoBack() }?.goBack() }
        val fwd = navButton("›", "Forward") { activeTab()?.webView?.takeIf { it.canGoForward() }?.goForward() }
        val reload = navButton("↻", "Reload") {
            activeTab()?.let { tab -> tab.webView?.reload() ?: attachWebView(tab, tab.url) }
        }
        addressInput = EditText(this).apply {
            hint = "Search or enter address"
            setTextColor(getColor(R.color.browser_text))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            textSize = 15f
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
        val go = navButton("→", "Go") { navigateTo(addressInput.text.toString()) }
        row.addView(back); row.addView(fwd); row.addView(reload); row.addView(addressInput); row.addView(go)
        root.addView(row)

        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            visibility = View.GONE
        }
        root.addView(progress)

        if (!::container.isInitialized) {
            container = FrameLayout(this).apply {
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f
                )
            }
        }
        root.addView(container)

        // Android 15 enforces edge-to-edge. Earlier versions fit system bars by default.
        if (Build.VERSION.SDK_INT >= 35) {
            root.setOnApplyWindowInsetsListener { view, insets ->
                val safe = insets.getInsets(WindowInsets.Type.systemBars() or
                    WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
                insets
            }
        }

        setContentView(root)
    }

    private fun showMenu(anchor: View) {
        val page = activeTab()?.webView
        val link = page?.url?.takeIf { Uri.parse(it).scheme in listOf("http", "https") }
        val sizes = listOf(75, 90, 100, 110, 125, 150, 175, 200)
        val zoom = prefs.getInt("zoom", 100)
        android.widget.PopupMenu(this, anchor).apply {
            menu.add("Home").setOnMenuItemClickListener { navigateTo(homeUrl); true }
            menu.add("Share page").apply {
                isEnabled = link != null
                setOnMenuItemClickListener {
                    val share = android.content.Intent(android.content.Intent.ACTION_SEND)
                        .setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT, link)
                    startActivity(android.content.Intent.createChooser(share, "Share page"))
                    true
                }
            }
            menu.add("Find in page").apply {
                isEnabled = page != null
                setOnMenuItemClickListener {
                    val query = EditText(this@MainActivity).apply { hint = "Find in page"; isSingleLine = true }
                    val dialog = android.app.AlertDialog.Builder(this@MainActivity)
                        .setView(query).setPositiveButton("Next", null).setNegativeButton("Previous", null)
                        .setNeutralButton("Done", null).setOnDismissListener { page?.clearMatches() }.show()
                    query.addTextChangedListener(object : android.text.TextWatcher {
                        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                        override fun afterTextChanged(s: android.text.Editable?) {
                            if (s.isNullOrEmpty()) page?.clearMatches() else page?.findAllAsync(s.toString())
                        }
                    })
                    dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).setOnClickListener { page?.findNext(true) }
                    dialog.getButton(android.app.AlertDialog.BUTTON_NEGATIVE).setOnClickListener { page?.findNext(false) }
                    true
                }
            }
            menu.add("Text size · $zoom%").setOnMenuItemClickListener {
                android.app.AlertDialog.Builder(this@MainActivity).setTitle("Text size")
                    .setSingleChoiceItems(sizes.map { "$it%" }.toTypedArray(), sizes.indexOf(zoom)) { dialog, index ->
                        prefs.edit().putInt("zoom", sizes[index]).apply()
                        tabs.forEach { it.webView?.settings?.textZoom = sizes[index] }
                        dialog.dismiss()
                    }.show()
                true
            }
            menu.add("Default search engine").setOnMenuItemClickListener {
                val names = providers.keys.toTypedArray()
                android.app.AlertDialog.Builder(this@MainActivity).setTitle("Default search engine")
                    .setSingleChoiceItems(names, names.indexOf(provider)) { dialog, index ->
                        prefs.edit().putString("provider", names[index]).apply()
                        dialog.dismiss()
                    }.show()
                true
            }
            show()
        }
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density + 0.5f).toInt()

    private fun navButton(label: String, description: String, onClick: (View) -> Unit): TextView =
        TextView(this).apply {
            text = label
            textSize = 20f
            gravity = Gravity.CENTER
            setTextColor(getColor(R.color.browser_text))
            contentDescription = description
            minWidth = dp(48)
            minHeight = dp(48)
            isFocusable = true
            setOnClickListener(onClick)
        }

    private fun refreshTabStrip() {
        tabStrip.removeAllViews()
        for (tab in tabs) {
            val chip = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(10), 0, 0, 0)
                background = if (tab.id == activeId)
                    android.graphics.drawable.ColorDrawable(getColor(R.color.active_tab))
                else null
            }
            val titleView = TextView(this).apply {
                setTextColor(getColor(R.color.browser_text))
                text = tab.title.ifBlank { tab.url }.take(160)
                isSingleLine = true
                maxWidth = dp(140)
                minHeight = dp(48)
                gravity = Gravity.CENTER_VERTICAL
                ellipsize = TextUtils.TruncateAt.END
                textSize = 13f
            }
            titleView.setOnClickListener { switchTo(tab.id) }
            val close = navButton("×", "Close ${titleView.text}") { closeTab(tab.id) }
            chip.addView(titleView)
            chip.addView(close)
            tabStrip.addView(chip)
        }
        tabScroll.post {
            val chip = tabStrip.getChildAt(tabs.indexOfFirst { it.id == activeId }) ?: return@post
            if (chip.left < tabScroll.scrollX) tabScroll.scrollTo(chip.left, 0)
            else if (chip.right > tabScroll.scrollX + tabScroll.width) tabScroll.scrollTo(chip.right - tabScroll.width, 0)
        }
    }

    // ------------------------------------------------------------- tabs

    private fun activeTab(): Tab? = tabs.firstOrNull { it.id == activeId }

    private fun openTab(url: String) {
        addressInput.clearFocus()
        addressInput.error = null
        activeTab()?.webView?.visibility = View.GONE
        progress.visibility = View.GONE
        val tab = Tab(id = nextId++, url = url, title = url)
        tabs.add(tab)
        activeId = tab.id
        attachWebView(tab, url)
        refreshTabStrip()
    }

    private fun switchTo(id: Int) {
        val target = tabs.firstOrNull { it.id == id } ?: return
        if (id == activeId) return
        addressInput.clearFocus()
        addressInput.error = null
        activeTab()?.webView?.visibility = View.GONE
        progress.visibility = View.GONE
        activeId = id
        target.lastUsedMs = SystemClock.elapsedRealtime()
        if (target.webView == null) {
            attachWebView(target, target.url) // lazy recreation after reclaim
        } else {
            target.webView?.visibility = View.VISIBLE
            target.webView?.requestFocus()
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
            openTab(homeUrl)
            return
        }
        if (activeId == id) {
            activeId = -1
            switchTo(tabs[minOf(idx, tabs.lastIndex)].id)
            return
        }
        refreshTabStrip()
    }

    private fun attachWebView(tab: Tab, url: String) {
        reclaimBackgroundTabs()
        val wv = WebView(this).apply {
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
            )
            settings.apply {
                javaScriptEnabled = true
                domStorageEnabled = true
                textZoom = prefs.getInt("zoom", 100)
                builtInZoomControls = true
                displayZoomControls = false
                mediaPlaybackRequiresUserGesture = false
                setSupportMultipleWindows(false)
            }
            webViewClient = object : WebViewClient() {
                override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
                    if (tab.webView !== view) return
                    tab.url = url
                    if (tab.id == activeId && !addressInput.hasFocus()) addressInput.setText(url)
                }

                override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                    if (tab.webView === view) {
                        container.removeView(view)
                        tab.webView = null
                        view.destroy()
                        if (activeId == tab.id) {
                            this@MainActivity.progress.visibility = View.GONE
                            addressInput.error = "Page stopped. Tap Reload to try again."
                        }
                    }
                    return true
                }
            }
            webChromeClient = object : WebChromeClient() {
                override fun onProgressChanged(view: WebView, newProgress: Int) {
                    if (tab.id != activeId || tab.webView !== view) return
                    val bar = this@MainActivity.progress
                    bar.progress = newProgress
                    bar.visibility = if (newProgress in 1..99) View.VISIBLE else View.GONE
                }

                override fun onReceivedTitle(view: WebView, title: String?) {
                    if (tab.webView !== view) return
                    val label = (title?.takeUnless { it.isBlank() } ?: tab.url).take(160)
                    if (tab.title == label) return
                    tab.title = label
                    val index = tabs.indexOfFirst { it === tab }
                    val chip = tabStrip.getChildAt(index) as? LinearLayout ?: return
                    (chip.getChildAt(0) as TextView).text = label
                    chip.getChildAt(1).contentDescription = "Close $label"
                }
            }
        }
        tab.webView = wv
        tab.lastUsedMs = SystemClock.elapsedRealtime()
        // A restored page can run its first script before the first layout (0 × 0).
        wv.addOnLayoutChangeListener(object : View.OnLayoutChangeListener {
            override fun onLayoutChange(v: View, left: Int, top: Int, right: Int, bottom: Int,
                                        oldLeft: Int, oldTop: Int, oldRight: Int, oldBottom: Int) {
                if (right <= left || bottom <= top) return
                v.removeOnLayoutChangeListener(this)
                if (tab.webView === wv && wv.url == null) wv.loadUrl(url)
            }
        })
        container.addView(wv)
        addressInput.setText(url)
        addressInput.error = null
        wv.requestFocus()
    }

    /** Destroy LRU background WebViews beyond the Rust budget. Metadata survives. */
    private fun reclaimBackgroundTabs() {
        if (tabs.size <= maxBackgroundRenderers + 1) return
        val background = tabs.asSequence().filter { it.id != activeId && it.webView != null }
        if (background.count() <= maxBackgroundRenderers) return
        val tab = background.minBy { it.lastUsedMs }
        val view = tab.webView ?: return
        tab.webView = null
        container.removeView(view)
        view.destroy()
        Log.i(TAG, "reclaimed tab ${tab.id} (budget=$maxBackgroundRenderers)")
    }

    // ------------------------------------------------------------- nav

    private fun navigateTo(input: String) {
        val url = normalize(input) ?: run {
            addressInput.error = "Enter a valid HTTP or HTTPS address."
            return
        }
        addressInput.error = null
        val tab = activeTab() ?: run { openTab(url); return }
        getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(addressInput.windowToken, 0)
        tab.lastUsedMs = SystemClock.elapsedRealtime()
        addressInput.clearFocus()
        tab.url = url
        if (tab.webView == null) attachWebView(tab, url) else tab.webView?.loadUrl(url)
        tab.webView?.requestFocus()
    }

    private fun normalize(input: String): String? {
        val t = input.trim()
        if (t.isEmpty()) return homeUrl
        val address = when {
            t.contains("://") -> t
            t.none { it.isWhitespace() } && t.contains('.') -> "https://$t"
            else -> return (providers[provider] ?: providers.getValue("Google")) + URLEncoder.encode(t, "UTF-8")
        }
        val uri = Uri.parse(address).normalizeScheme()
        if (uri.scheme != "https" && uri.scheme != "http") return null
        val host = uri.host ?: return null
        return uri.toString().takeIf { host.isNotEmpty() && host.none(Char::isWhitespace) }
    }

    private fun totalRamMiB(): Long {
        val mi = ActivityManager.MemoryInfo()
        (getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).getMemoryInfo(mi)
        return mi.totalMem / (1024 * 1024)
    }

    companion object {
        private const val TAG = "Ruzt"
    }
}
