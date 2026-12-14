import DictationCore
import Foundation

public typealias DictationUpdateCallback = @convention(c) (UnsafePointer<CChar>) -> Void
public typealias DictationStartCallback = @convention(c) (UnsafePointer<CChar>?) -> Void
public typealias DictationStopCallback = @convention(c) (UnsafePointer<CChar>) -> Void

@_cdecl("chalie_dictation_start")
public func chalieDictationStart(_ update: DictationUpdateCallback, _ done: DictationStartCallback) {
  guard #available(iOS 26.0, macOS 26.0, *) else {
    "RECOGNIZER_UNAVAILABLE".withCString { done($0) }
    return
  }
  Task { @MainActor in
    do {
      try await Dictation.shared.start { change in
        guard let data = try? JSONEncoder().encode(change),
              let json = String(data: data, encoding: .utf8) else { return }
        json.withCString { update($0) }
      }
      done(nil)
    } catch {
      DictationFailure.code(error).withCString { done($0) }
    }
  }
}

@_cdecl("chalie_dictation_stop")
public func chalieDictationStop(_ done: DictationStopCallback) {
  guard #available(iOS 26.0, macOS 26.0, *) else {
    "".withCString { done($0) }
    return
  }
  Task { @MainActor in
    let text = await Dictation.shared.stop()
    text.withCString { done($0) }
  }
}
