import GameController
import UIKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let config = UISceneConfiguration(name: nil, sessionRole: session.role)
        config.delegateClass = SceneDelegate.self
        return config
    }
}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = ProbeController()
        window.makeKeyAndVisible()
        self.window = window
    }
}

final class ProbeController: UIViewController {
    private var wantsLock = false
    private let label = UILabel()
    private var lines: [String] = []
    private var lockedDeltas = 0
    private var freeDeltas = 0
    private var total: (Float, Float) = (0, 0)
    private var lastTouch = "none"
    private let start = CACurrentMediaTime()

    override var prefersPointerLocked: Bool { wantsLock }

    private var isLocked: Bool { view.window?.windowScene?.pointerLockState?.isLocked ?? false }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        label.numberOfLines = 0
        label.font = .monospacedSystemFont(ofSize: 15, weight: .regular)
        label.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor, constant: 24),
            label.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -24),
            label.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 24),
        ])
        NotificationCenter.default.addObserver(self, selector: #selector(lockChanged), name: UIPointerLockState.didChangeNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(mouseConnected), name: .GCMouseDidConnect, object: nil)
        GCMouse.mice().forEach(attach)
        log("launched: mice \(GCMouse.mice().count)")
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        becomeFirstResponder()
        let window = view.window?.bounds.size ?? .zero
        let screen = view.window?.windowScene?.screen.bounds.size ?? .zero
        log("window \(Int(window.width))x\(Int(window.height)) of screen \(Int(screen.width))x\(Int(screen.height)), pointerLockState \(view.window?.windowScene?.pointerLockState == nil ? "nil" : "present")")
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let touch = touches.first else { return }
        lastTouch = describe(touch.type)
        wantsLock = !isLocked
        log("press \(lastTouch): prefersPointerLocked = \(wantsLock)")
        setNeedsUpdateOfPrefersPointerLocked()
        for delay in [0.1, 0.5, 1.0, 2.0] {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let self else { return }
                self.log("  +\(delay)s locked \(self.isLocked)")
            }
        }
    }

    override var canBecomeFirstResponder: Bool { true }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        for press in presses {
            let code = press.key?.keyCode.rawValue ?? -1
            log("key press code \(code) (Esc is 41) while locked \(isLocked)")
            if press.key?.keyCode == .keyboardEscape && wantsLock {
                wantsLock = false
                setNeedsUpdateOfPrefersPointerLocked()
                log("Esc: prefersPointerLocked = false")
            }
        }
        super.pressesBegan(presses, with: event)
    }

    @objc private func lockChanged(_ note: Notification) {
        log("pointerLockState changed: locked \(isLocked)")
    }

    @objc private func mouseConnected(_ note: Notification) {
        guard let mouse = note.object as? GCMouse else { return }
        attach(mouse)
        log("mouse connected: mice \(GCMouse.mice().count)")
    }

    private func attach(_ mouse: GCMouse) {
        mouse.mouseInput?.mouseMovedHandler = { [weak self] _, dx, dy in
            guard let self else { return }
            if self.isLocked {
                self.lockedDeltas += 1
                self.total = (self.total.0 + dx, self.total.1 + dy)
            } else {
                self.freeDeltas += 1
            }
            self.render()
        }
    }

    private func describe(_ type: UITouch.TouchType) -> String {
        switch type {
        case .direct: return "direct (finger)"
        case .indirectPointer: return "indirectPointer (mouse/trackpad)"
        default: return "touch type \(type.rawValue)"
        }
    }

    private func log(_ line: String) {
        let stamped = String(format: "%7.3f ", CACurrentMediaTime() - start) + line
        NSLog("PointerProbe %@", stamped)
        lines.append(stamped)
        if lines.count > 18 { lines.removeFirst(lines.count - 18) }
        render()
    }

    private func render() {
        let head = [
            isLocked ? "LOCKED" : "Free / not locked",
            "prefersPointerLocked \(wantsLock)  last press \(lastTouch)",
            "GCMouse deltas while locked \(lockedDeltas), while free \(freeDeltas), locked total (\(Int(total.0)), \(Int(total.1)))",
            "Click anywhere to request the lock; click again to release.",
            "",
        ]
        label.text = (head + lines).joined(separator: "\n")
    }
}
