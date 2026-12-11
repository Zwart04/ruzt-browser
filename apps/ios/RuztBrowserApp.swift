import SwiftUI
import WebKit

/// Ruzt Browser — iOS skeleton shell (untested on a Mac; see README.md).
/// Mirrors the desktop design: system WKWebView engine, one compact
/// address row, tabs as metadata + lazily-created WKWebViews.

struct Tab: Identifiable {
    let id = UUID()
    var url: URL
    var title: String = ""
    var webView: WKWebView?
}

final class BrowserModel: ObservableObject {
    @Published var tabs: [Tab] = []
    @Published var activeID: UUID?
    @Published var addressText: String = ""

    var activeTab: Tab? {
        tabs.first { $0.id == activeID }
    }

    func openTab(url: URL) {
        let tab = Tab(url: url)
        tabs.append(tab)
        activeID = tab.id
        addressText = url.absoluteString
    }

    func navigate(to text: String) {
        guard let idx = tabs.firstIndex(where: { $0.id == activeID }) else { return }
        let url = Self.normalize(text)
        tabs[idx].url = url
        if tabs[idx].webView == nil {
            tabs[idx].webView = makeWebView(for: url, tabID: tabs[idx].id)
        } else {
            tabs[idx].webView?.load(URLRequest(url: url))
        }
        addressText = url.absoluteString
    }

    func makeWebView(for url: URL, tabID: UUID) -> WKWebView {
        let config = WKWebViewConfiguration()
        // Per-profile isolation hook: assign a WKWebsiteDataStore here
        // once profiles land (default store for this skeleton).
        let webView = WKWebView(frame: .zero, configuration: config)
        webView.load(URLRequest(url: url))
        return webView
    }

    static func normalize(_ text: String) -> URL {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.contains("://"), let u = URL(string: t) { return u }
        if !t.contains(" "), t.contains("."), let u = URL(string: "https://" + t) { return u }
        let q = t.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? t
        return URL(string: "https://duckduckgo.com/?q=\(q)")!
    }
}

struct WebViewContainer: UIViewRepresentable {
    let webView: WKWebView
    func makeUIView(context: Context) -> WKWebView { webView }
    func updateUIView(_ uiView: WKWebView, context: Context) {}
}

struct ContentView: View {
    @StateObject private var model = BrowserModel()

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Button("‹") { model.activeTab?.webView?.goBack() }
                Button("›") { model.activeTab?.webView?.goForward() }
                Button("↻") { model.activeTab?.webView?.reload() }
                TextField("Search or enter address", text: $model.addressText,
                          onCommit: { model.navigate(to: model.addressText) })
                    .textFieldStyle(RoundedBorder())
                    .autocapitalization(.none)
                    .disableAutocorrection(true)
                Button("→") { model.navigate(to: model.addressText) }
                Button("+") { model.openTab(url: URL(string: "https://duckduckgo.com/")!) }
            }
            .padding(8)
            if let wv = model.activeTab?.webView {
                WebViewContainer(webView: wv)
            } else {
                Spacer()
            }
        }
        .onAppear {
            model.openTab(url: URL(string: "https://duckduckgo.com/")!)
        }
    }
}

@main
struct RuztBrowserApp: App {
    var body: some Scene {
        WindowGroup { ContentView() }
    }
}
