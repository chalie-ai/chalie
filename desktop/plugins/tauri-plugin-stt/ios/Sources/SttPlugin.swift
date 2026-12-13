import DictationCore
import SwiftRs
import Tauri
import UIKit
import WebKit

class StartArgs: Decodable {
  let channel: Channel
}

class SttPlugin: Plugin {
  @objc public func start(_ invoke: Invoke) throws {
    guard #available(iOS 26.0, *) else {
      invoke.reject("RECOGNIZER_UNAVAILABLE")
      return
    }
    let args = try invoke.parseArgs(StartArgs.self)
    let channel = args.channel
    Task { @MainActor in
      do {
        try await Dictation.shared.start { update in try? channel.send(update) }
        invoke.resolve()
      } catch {
        invoke.reject(DictationFailure.code(error))
      }
    }
  }

  @objc public func stop(_ invoke: Invoke) throws {
    guard #available(iOS 26.0, *) else {
      invoke.resolve(["text": ""])
      return
    }
    Task { @MainActor in
      let text = await Dictation.shared.stop()
      invoke.resolve(["text": text])
    }
  }
}

@_cdecl("init_plugin_stt")
func initPlugin() -> Plugin {
  return SttPlugin()
}
