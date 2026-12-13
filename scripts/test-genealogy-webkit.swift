// An invisible, non-persistent WKWebView runs the real bundled plugin and jQuery
// against synthetic PHP-rendered forms. No installed ArchiveWiki is accessed.
import Cocoa
import WebKit

final class Runner: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let assertions: String

    init(base: URL, assertions: String) {
        self.assertions = assertions
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        self.view = WKWebView(frame: NSRect(x: 0, y: 0, width: 1000, height: 760), configuration: config)
        super.init()
        view.navigationDelegate = self
        view.loadFileURL(base.appendingPathComponent("index.html"), allowingReadAccessTo: base)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // Await jQuery's ready queue: the plugin registered its event handlers in
        // an earlier ready callback, so assertions don't race DOM initialization.
        let script = "await new Promise(resolve => window.jQuery(resolve)); return (" + assertions + ");"
        webView.callAsyncJavaScript(script, arguments: [:], in: nil, in: .page) { result in
            switch result {
            case .success(let value):
                guard let message = value as? String, message.hasPrefix("PASS:") else {
                    fputs("FAIL: Accessibility checks did not report a result.\n", stderr); exit(1)
                }
                print(message)
                exit(0)
            case .failure(let error):
                fputs("FAIL: \(error)\n", stderr)
                exit(1)
            }
        }
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        fputs("FAIL loading the synthetic accessibility fixture: \(error)\n", stderr)
        exit(1)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        fputs("FAIL loading the synthetic accessibility fixture: \(error)\n", stderr)
        exit(1)
    }
}

guard CommandLine.arguments.count == 3 else {
    fputs("Usage: test-genealogy-webkit <fixture-directory> <assertions.js>\n", stderr)
    exit(1)
}
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let base = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let assertions = try String(contentsOfFile: CommandLine.arguments[2], encoding: .utf8)
let test = Runner(base: base, assertions: assertions)
DispatchQueue.main.asyncAfter(deadline: .now() + 30) {
    fputs("FAIL: WKWebView accessibility fixture timed out.\n", stderr)
    exit(2)
}
withExtendedLifetime(test) { app.run() }
