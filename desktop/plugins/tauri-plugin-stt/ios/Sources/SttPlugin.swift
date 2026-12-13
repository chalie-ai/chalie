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
