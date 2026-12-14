import Foundation
import WebKit

@MainActor
private final class YouTubeProbe: NSObject, WKScriptMessageHandler {
    let endpoint: URL

    init(endpoint: URL) {
        self.endpoint = endpoint
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        let origin = message.frameInfo.securityOrigin
        guard message.frameInfo.isMainFrame, origin.protocol == "https",
              origin.host == "m.youtube.com" || origin.host == "www.youtube.com",
              let sample = message.body as? String, sample.utf8.count <= 4096 else { return }
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.httpBody = Data(sample.utf8)
        URLSession.shared.dataTask(with: request).resume()
    }
}

@MainActor
func installYouTubeProbe(_ controller: WKUserContentController) {
    guard let address = ProcessInfo.processInfo.environment["RUZT_SMOKE_REPORT_URL"],
          let endpoint = URL(string: address), endpoint.scheme == "http", endpoint.host == "localhost",
          let resource = Bundle.main.url(forResource: "youtube_probe", withExtension: "js"),
          let script = try? String(contentsOf: resource, encoding: .utf8) else {
        fatalError("Missing local YouTube smoke fixture or observer script")
    }
    let source = script + """

    if (['www.youtube.com', 'm.youtube.com'].includes(location.hostname) && location.pathname === '/watch') {
        observeYoutube(state => webkit.messageHandlers.playback.postMessage(JSON.stringify(state)));
    }
    """
    let world = WKContentWorld.world(name: "RuztPlaybackProbe")
    controller.addScriptMessageHandler(YouTubeProbe(endpoint: endpoint), contentWorld: world, name: "playback")
    controller.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentEnd,
        forMainFrameOnly: true, in: world))
}
