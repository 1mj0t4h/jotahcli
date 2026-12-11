import AppKit
import CommonCrypto
import Foundation
import IOKit.pwr_mgt

struct PasswordRecord: Decodable {
    let algorithm: String
    let iterations: Int
    let salt: String
    let hash: String
}

func validPassword(_ password: String, record: PasswordRecord) -> Bool {
    guard record.algorithm == "pbkdf2-sha256", record.iterations > 0,
          record.iterations <= Int(UInt32.max), let salt = Data(base64Encoded: record.salt),
          let expected = Data(base64Encoded: record.hash), !salt.isEmpty, !expected.isEmpty else { return false }
    let bytes = Array(password.utf8)
    var output = [UInt8](repeating: 0, count: expected.count)
    let result = bytes.withUnsafeBytes { passwordBytes in
        salt.withUnsafeBytes { saltBytes in
            CCKeyDerivationPBKDF(CCPBKDFAlgorithm(kCCPBKDF2),
                passwordBytes.bindMemory(to: Int8.self).baseAddress, bytes.count,
                saltBytes.bindMemory(to: UInt8.self).baseAddress, salt.count,
                CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256), UInt32(record.iterations),
                &output, output.count)
        }
    }
    guard result == kCCSuccess else { return false }
    return zip(output, expected).reduce(UInt8(0)) { $0 | ($1.0 ^ $1.1) } == 0
}

final class Shield: NSWindow {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
}

final class App: NSObject, NSApplicationDelegate {
    let record: PasswordRecord
    var shields: [Shield] = []
    let field = NSSecureTextField(frame: NSRect(x: 12, y: 12, width: 180, height: 26))
    var power: IOPMAssertionID = 0
    var focusTimer: Timer?
    var activityTimer: Timer?
    var activity: IOPMAssertionID = 0

    init(record: PasswordRecord) { self.record = record }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        IOPMAssertionCreateWithName(kIOPMAssertionTypeNoDisplaySleep as CFString,
                                    IOPMAssertionLevel(kIOPMAssertionLevelOn),
                                    "jotah afk" as CFString, &power)
        declareActivity()
        activityTimer = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.declareActivity() }
        for screen in NSScreen.screens {
            let window = Shield(contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false, screen: screen)
            window.backgroundColor = NSColor.black.withAlphaComponent(0.25)
            window.isOpaque = false
            window.level = .screenSaver
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
            window.ignoresMouseEvents = false
            window.orderFrontRegardless()
            shields.append(window)
        }
        guard let main = shields.first else { NSApp.terminate(nil); return }
        let panel = NSVisualEffectView(frame: NSRect(x: (main.frame.width - 270) / 2, y: main.frame.height - 68, width: 270, height: 56))
        panel.material = .hudWindow
        panel.blendingMode = .withinWindow
        panel.state = .active
        panel.wantsLayer = true
        panel.layer?.cornerRadius = 8
        let button = NSButton(frame: NSRect(x: 198, y: 12, width: 64, height: 26))
        button.title = "enter"
        button.bezelStyle = .rounded
        button.target = self
        button.action = #selector(unlock)
        button.keyEquivalent = "\r"
        field.placeholderString = "password"
        panel.addSubview(field)
        panel.addSubview(button)
        main.contentView?.addSubview(panel)
        main.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        main.makeFirstResponder(field)
        focusTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self, weak main] _ in
            guard let self, let main else { return }
            if !NSApp.isActive { NSApp.activate(ignoringOtherApps: true) }
            if !main.isKeyWindow { main.makeKeyAndOrderFront(nil) }
            if main.firstResponder !== self.field.currentEditor() { main.makeFirstResponder(self.field) }
        }
    }

    func declareActivity() {
        IOPMAssertionDeclareUserActivity("jotah afk" as CFString, IOPMUserActiveType(kIOPMUserActiveLocal.rawValue), &activity)
    }

    @objc func unlock() {
        let value = field.stringValue
        field.stringValue = ""
        if !value.isEmpty && validPassword(value, record: record) { NSApp.terminate(nil) }
        else { NSSound.beep() }
    }
    func applicationWillTerminate(_ notification: Notification) {
        focusTimer?.invalidate()
        activityTimer?.invalidate()
        if activity != 0 { IOPMAssertionRelease(activity) }
        if power != 0 { IOPMAssertionRelease(power) }
    }
}

let args = CommandLine.arguments
if args.count < 2 || (args[1] != "--check" && args[1] != "--run") {
    fputs("uso: afk --run archivo\n", stderr); exit(1)
}
guard args.count == 3, let data = try? Data(contentsOf: URL(fileURLWithPath: args[2])),
      let record = try? JSONDecoder().decode(PasswordRecord.self, from: data),
      record.algorithm == "pbkdf2-sha256", record.iterations > 0,
      record.iterations <= Int(UInt32.max), let salt = Data(base64Encoded: record.salt), !salt.isEmpty,
      let hash = Data(base64Encoded: record.hash), !hash.isEmpty else {
    fputs("no se pudo leer la contraseña: corre jotah pass\n", stderr); exit(1)
}
if args[1] == "--check" {
    let input = readLine() ?? ""
    exit(validPassword(input, record: record) ? 0 : 1)
}
let application = NSApplication.shared
let delegate = App(record: record)
application.delegate = delegate
application.run()
