import SwiftUI
import WebKit

private enum SearchProvider: String, CaseIterable {
    case google = "Google", duck = "DuckDuckGo", bing = "Bing"

    var home: URL {
        switch self {
        case .google: URL(string: "https://www.google.com/")!
        case .duck: URL(string: "https://duckduckgo.com/")!
        case .bing: URL(string: "https://www.bing.com/")!
        }
    }

    func destination(_ input: String) -> URL? {
        let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.isEmpty { return home }
        if text.contains("://") || (text.contains(".") && !text.contains(where: { $0.isWhitespace })) {
            guard let url = URL(string: text.contains("://") ? text : "https://" + text),
                  let scheme = url.scheme?.lowercased(), ["http", "https"].contains(scheme),
                  let host = url.host, !host.isEmpty else { return nil }
            return url
        }
        var query = URLComponents(url: home, resolvingAgainstBaseURL: false)
        if self != .duck { query?.path = "/search" }
        query?.queryItems = [URLQueryItem(name: "q", value: text)]
        let encoded = query?.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        query?.percentEncodedQuery = encoded
        return query?.url
    }
}

@MainActor
private final class Tab: NSObject, ObservableObject, WKNavigationDelegate {
    let webView: WKWebView
    private var initialURL: URL?
    @Published var address: String
    @Published private(set) var title = ""
    @Published var error: String?
    @Published var back = false
    @Published var forward = false
    private var urlObservation: NSKeyValueObservation?
    private var titleObservation: NSKeyValueObservation?

    var isPrivate: Bool { !webView.configuration.websiteDataStore.isPersistent }

    init(url: URL, isPrivate: Bool) {
        let config = WKWebViewConfiguration()
        if isPrivate { config.websiteDataStore = .nonPersistent() }
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = .audio
        #if RUZT_YOUTUBE_SMOKE
        if !isPrivate { installYouTubeProbe(config.userContentController) }
        #endif
        webView = WKWebView(frame: .zero, configuration: config)
        initialURL = url
        address = url.absoluteString
        super.init()
        webView.navigationDelegate = self
        webView.isFindInteractionEnabled = true
        urlObservation = webView.observe(\.url) { [weak self] _, _ in
            Task { @MainActor in self?.syncAddress() }
        }
        titleObservation = webView.observe(\.title) { [weak self] _, _ in
            Task { @MainActor in
                guard let self else { return }
                self.title = String((self.webView.title ?? "").prefix(160))
            }
        }
    }

    // Inline video and viewport scripts need a visible, laid-out web view.
    func startIfNeeded() {
        guard let url = initialURL else { return }
        initialURL = nil
        webView.load(URLRequest(url: url))
    }

    func syncAddress() {
        if let url = webView.url { address = url.absoluteString }
        back = webView.canGoBack
        forward = webView.canGoForward
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        error = nil
        syncAddress()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError failure: Error) {
        if (failure as NSError).code != NSURLErrorCancelled { error = failure.localizedDescription }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        error = "Page stopped. Tap Reload to try again."
    }
}

private struct WebViewContainer: UIViewRepresentable {
    let webView: WKWebView
    func makeUIView(context: Context) -> WKWebView { webView }
    func updateUIView(_ uiView: WKWebView, context: Context) {}
}

private struct BrowserPage: View {
    @ObservedObject var tab: Tab
    @Binding var provider: SearchProvider
    @State private var input = ""
    @AppStorage("pageZoom") private var zoom = 100
    @FocusState private var editing: Bool

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Button("Back", systemImage: "chevron.left") { tab.webView.goBack() }.disabled(!tab.back)
                Button("Forward", systemImage: "chevron.right") { tab.webView.goForward() }.disabled(!tab.forward)
                TextField("Search or enter address", text: $input)
                    .textFieldStyle(.roundedBorder).keyboardType(.webSearch).submitLabel(.go)
                    .textInputAutocapitalization(.never).autocorrectionDisabled().focused($editing)
                    .onSubmit {
                        guard let url = provider.destination(input) else {
                            tab.error = "Enter a valid HTTP or HTTPS address."
                            return
                        }
                        tab.error = nil
                        tab.webView.load(URLRequest(url: url))
                    }
                    .onChange(of: tab.address, initial: true) { _, url in if !editing { input = url } }
                    .onChange(of: editing) { _, focused in if !focused { input = tab.address } }
                Button("Reload", systemImage: "arrow.clockwise") { tab.webView.reload() }
                Menu("Settings", systemImage: "ellipsis.circle") {
                    Button("Home", systemImage: "house") {
                        editing = false
                        tab.webView.load(URLRequest(url: provider.home))
                    }
                    if let url = tab.webView.url, ["https", "http"].contains(url.scheme?.lowercased() ?? "") {
                        ShareLink(item: url) { Label("Share page", systemImage: "square.and.arrow.up") }
                    }
                    Button("Find in page", systemImage: "magnifyingglass") {
                        editing = false
                        tab.webView.findInteraction?.presentFindNavigator(showingReplace: false)
                    }
                    Picker("Page zoom", selection: $zoom) {
                        ForEach([75, 90, 100, 110, 125, 150, 175, 200], id: \.self) { Text("\($0)%") }
                    }
                    Picker("Default search engine", selection: $provider) {
                        ForEach(SearchProvider.allCases, id: \.self) { Text($0.rawValue) }
                    }
                }
            }.labelStyle(.iconOnly).padding(.horizontal, 8).frame(minHeight: 44)
            if let error = tab.error { Text(error).font(.footnote).padding(6) }
            WebViewContainer(webView: tab.webView)
                .onChange(of: zoom, initial: true) { _, value in tab.webView.pageZoom = CGFloat(value) / 100 }
                .onAppear { tab.startIfNeeded() }
        }
    }
}

private struct TabChoice: View {
    @ObservedObject var tab: Tab
    let select: () -> Void

    var body: some View {
        let label = tab.title.isEmpty ? String(tab.address.prefix(160)) : tab.title
        Button((tab.isPrivate ? "Private · " : "") + label, action: select)
    }
}

private struct ContentView: View {
    @AppStorage("provider") private var provider = SearchProvider.google
    @State private var tabs: [Tab] = []
    @State private var active = 0

    private func open(_ url: URL, isPrivate: Bool = false) {
        tabs.append(Tab(url: url, isPrivate: isPrivate))
        active = tabs.count - 1
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Menu {
                    ForEach(tabs.indices, id: \.self) { index in
                        TabChoice(tab: tabs[index]) { active = index }
                    }
                } label: { Label("Tabs (\(tabs.count))", systemImage: "square.on.square") }
                Spacer()
                if tabs.indices.contains(active), tabs[active].isPrivate {
                    Text("Private").font(.caption.weight(.semibold))
                }
                Button("New private tab", systemImage: "lock") { open(provider.home, isPrivate: true) }
                    .labelStyle(.iconOnly).frame(minWidth: 44, minHeight: 44)
                Button("New tab", systemImage: "plus") { open(provider.home) }
                Button("Close tab", systemImage: "xmark") {
                    tabs.remove(at: active).webView.stopLoading()
                    if tabs.isEmpty { open(provider.home) } else { active = min(active, tabs.count - 1) }
                }.disabled(tabs.isEmpty)
            }.padding(.horizontal).frame(minHeight: 44)
            if tabs.indices.contains(active) {
                BrowserPage(tab: tabs[active], provider: $provider).id(ObjectIdentifier(tabs[active]))
            }
        }
        .onAppear {
            if tabs.isEmpty {
                let start = ProcessInfo.processInfo.environment["RUZT_START_URL"] ?? ""
                open(provider.destination(start) ?? provider.home,
                     isPrivate: ProcessInfo.processInfo.arguments.contains("--private"))
            }
        }
    }
}

@main
struct RuztBrowserApp: App {
    var body: some Scene { WindowGroup { ContentView() } }
}
