import AppKit

@main
enum SuperEditorMacOSMain {
    static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        app.run()
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 800, height: 600),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Super Editor (macOS Example)"
        window.center()
        window.contentView = EditorHostView(frame: window.contentRect(forFrameRect: window.frame))
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        self.window = window
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

/// Native AppKit view host where `NSTextInputClient` and Rust FFI bindings will attach.
final class EditorHostView: NSView {
    private let titleLabel: NSTextField = {
        let field = NSTextField(labelWithString: "Hello, World!")
        field.font = .systemFont(ofSize: 32, weight: .bold)
        field.alignment = .center
        return field
    }()

    private let subtitleLabel: NSTextField = {
        let field = NSTextField(labelWithString: "Super Editor RS — macOS Example")
        field.font = .systemFont(ofSize: 16, weight: .regular)
        field.textColor = .secondaryLabelColor
        field.alignment = .center
        return field
    }()

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true

        let stack = NSStackView(views: [titleLabel, subtitleLabel])
        stack.orientation = .vertical
        stack.alignment = .centerX
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false

        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.centerXAnchor.constraint(equalTo: centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }
}
