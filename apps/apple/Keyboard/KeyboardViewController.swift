import SwiftUI
import UIKit

/// Copiera's keyboard: switch to it with the globe key to type items from the history and
/// snippets into any app. It types; it doesn't replace the normal keyboard, so it only has the
/// keys needed between insertions.
final class KeyboardViewController: UIInputViewController {
    private let model = KeyboardModel()
    private lazy var heightConstraint = view.heightAnchor.constraint(equalToConstant: 280)

    override func viewDidLoad() {
        super.viewDidLoad()
        model.controller = self

        let host = UIHostingController(rootView: KeyboardView(model: model, controller: self))
        host.view.backgroundColor = .clear
        addChild(host)
        host.view.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(host.view)
        NSLayoutConstraint.activate([
            host.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            host.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            host.view.topAnchor.constraint(equalTo: view.topAnchor),
            host.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        host.didMove(toParent: self)

        // Just below required, so it doesn't fight the system's own height while it sets up.
        heightConstraint.priority = UILayoutPriority(999)
        heightConstraint.isActive = true
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        // Reading the trait here makes UIKit lay out again when it changes (rotation).
        let height = Self.preferredHeight(for: traitCollection)
        if heightConstraint.constant != height { heightConstraint.constant = height }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        model.appear()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        model.disappear()
    }

    /// About the system keyboard's height: lower in landscape on iPhone.
    private static func preferredHeight(for traits: UITraitCollection) -> CGFloat {
        traits.verticalSizeClass == .compact ? 200 : 280
    }
}
