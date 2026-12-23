import SwiftUI
import UIKit

@main
struct SuperEditorVisionOSExampleApp: App {
    var body: some Scene {
        WindowGroup {
            EditorHostContainer()
                .frame(minWidth: 640, minHeight: 480)
        }
    }
}

/// Bridges a UIKit view into SwiftUI so `UITextInput` and Rust FFI bindings can attach cleanly.
struct EditorHostContainer: UIViewRepresentable {
    func makeUIView(context: Context) -> EditorHostView {
        EditorHostView()
    }

    func updateUIView(_ uiView: EditorHostView, context: Context) {}
}

final class EditorHostView: UIView {
    private let titleLabel: UILabel = {
        let label = UILabel()
        label.text = "Hello, World!"
        label.font = .preferredFont(forTextStyle: .extraLargeTitle)
        label.textAlignment = .center
        return label
    }()

    private let subtitleLabel: UILabel = {
        let label = UILabel()
        label.text = "Super Editor RS — visionOS Example"
        label.font = .preferredFont(forTextStyle: .title3)
        label.textColor = .secondaryLabel
        label.textAlignment = .center
        return label
    }()

    override init(frame: CGRect) {
        super.init(frame: frame)
        let stack = UIStackView(arrangedSubviews: [titleLabel, subtitleLabel])
        stack.axis = .vertical
        stack.alignment = .center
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
