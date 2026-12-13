import AVFoundation
import Speech
import SwiftRs
import Tauri
import UIKit
import WebKit

class StartArgs: Decodable {
  let channel: Channel
}

class SttPlugin: Plugin {
  private let engine = AVAudioEngine()

  private var channel: Channel?
  private var modern: AnyObject?
  private var recognizer: SFSpeechRecognizer?
  private var request: SFSpeechAudioBufferRecognitionRequest?
  private var task: SFSpeechRecognitionTask?

  private enum Failure: Error {
    case locale
    case assets
    case format
    case audio
    case recognizer
  }

  @available(iOS 26.0, *)
  private actor Modern {
    private let channel: Channel
    private let transcriber: SpeechTranscriber
    private let analyzer: SpeechAnalyzer
    private let inputs: AsyncStream<AnalyzerInput>
    private let sink: AsyncStream<AnalyzerInput>.Continuation
    private var settled = ""
    private var pending = ""
    private var listener: Task<Void, Never>?

    init(channel: Channel, transcriber: SpeechTranscriber, analyzer: SpeechAnalyzer) {
      self.channel = channel
      self.transcriber = transcriber
      self.analyzer = analyzer
      let made = AsyncStream.makeStream(of: AnalyzerInput.self)
      self.inputs = made.stream
      self.sink = made.continuation
    }

    nonisolated func capture(_ buffer: AVAudioPCMBuffer) {
      sink.yield(AnalyzerInput(buffer: buffer))
    }

    func begin() {
      let transcriber = self.transcriber
      listener = Task { [weak self] in
        do {
          for try await result in transcriber.results {
            await self?.accept(result)
          }
        } catch {}
      }
      Task {
        try? await analyzer.start(inputSequence: inputs)
      }
    }

    func end() async -> String {
      sink.finish()
      try? await analyzer.finalizeAndFinishThroughEndOfInput()
      if let listener = listener {
        await Modern.untilSettled(listener)
      }
      return whole()
    }

    private func accept(_ result: SpeechTranscriber.Result) {
      let spoken = Modern.plain(result.text)
      if result.isFinal {
        settled = Modern.joined(settled, spoken)
        pending = ""
      } else {
        pending = spoken
      }
      channel.send(["text": whole()] as JsonObject)
    }

    private func whole() -> String {
      Modern.joined(settled, pending)
    }

    private static func plain(_ text: AttributedString) -> String {
      String(text.characters).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func joined(_ settled: String, _ pending: String) -> String {
      [settled, pending].filter { !$0.isEmpty }.joined(separator: " ")
    }

    private static func untilSettled(_ listener: Task<Void, Never>) async {
      await withTaskGroup(of: Void.self) { group in
        group.addTask { await listener.value }
        group.addTask {
          try? await Task.sleep(nanoseconds: 2_000_000_000)
          listener.cancel()
        }
        await group.next()
        group.cancelAll()
      }
    }
  }

  @objc override public func checkPermissions(_ invoke: Invoke) {
    let speech = mapSpeech(SFSpeechRecognizer.authorizationStatus())
    let audio = mapAudio(AVAudioSession.sharedInstance().recordPermission)
    invoke.resolve(["speech": speech, "audio": audio])
  }

  @objc override public func requestPermissions(_ invoke: Invoke) {
    SFSpeechRecognizer.requestAuthorization { speechStatus in
      AVAudioSession.sharedInstance().requestRecordPermission { granted in
        let speech = self.mapSpeech(speechStatus)
        let audio = granted ? "granted" : "denied"
        invoke.resolve(["speech": speech, "audio": audio])
      }
    }
  }

  @objc public func start(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(StartArgs.self)
    ensureAuthorized { [weak self] authorized in
      guard let plugin = self else { return }
      guard authorized else {
        invoke.reject("PERMISSION_DENIED")
        return
      }
      Task { @MainActor in
        plugin.teardown()
        plugin.channel = args.channel
        if #available(iOS 26.0, *) {
          do {
            try await plugin.beginModern(channel: args.channel)
            invoke.resolve()
          } catch {
            plugin.teardown()
            invoke.reject(plugin.reason(error))
          }
        } else {
          do {
            try plugin.beginLegacy(channel: args.channel)
            invoke.resolve()
          } catch {
            plugin.teardown()
            invoke.reject(plugin.reason(error))
          }
        }
      }
    }
  }

  @objc public func stop(_ invoke: Invoke) throws {
    Task { @MainActor in
      if #available(iOS 26.0, *) {
        if let session = self.modern as? Modern {
          self.modern = nil
          let channel = self.channel
          self.channel = nil
          self.stopCapture()
          let text = await session.end()
          channel?.send(["text": text] as JsonObject)
          invoke.resolve()
          return
        }
      }
      self.channel = nil
      self.stopCapture()
      self.stopLegacy()
      invoke.resolve()
    }
  }

  @available(iOS 26.0, *)
  @MainActor
  private func beginModern(channel: Channel) async throws {
    guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current) else {
      throw Failure.locale
    }
    let transcriber = SpeechTranscriber(
      locale: locale,
      transcriptionOptions: [],
      reportingOptions: [.volatileResults],
      attributeOptions: [])
    let modules: [any SpeechModule] = [transcriber]
    if await AssetInventory.status(forModules: modules) != .installed {
      guard let install = try? await AssetInventory.assetInstallationRequest(supporting: modules) else {
        throw Failure.assets
      }
      do {
        try await install.downloadAndInstall()
      } catch {
        throw Failure.assets
      }
    }
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: modules) else {
      throw Failure.format
    }
    let session = Modern(channel: channel, transcriber: transcriber,
                         analyzer: SpeechAnalyzer(modules: modules))
    try startCapture(feeding: format) { session.capture($0) }
    modern = session
    await session.begin()
  }

  @MainActor
  private func beginLegacy(channel: Channel) throws {
    guard let recognizer = SFSpeechRecognizer(), recognizer.isAvailable else {
      throw Failure.recognizer
    }
    let request = SFSpeechAudioBufferRecognitionRequest()
    request.shouldReportPartialResults = true
    if #available(iOS 17.0, *), recognizer.supportsOnDeviceRecognition {
      request.requiresOnDeviceRecognition = true
    }
    self.recognizer = recognizer
    self.request = request
    task = recognizer.recognitionTask(with: request) { [weak self] result, error in
      if let result = result {
        channel.send(["text": result.bestTranscription.formattedString] as JsonObject)
      }
      if error != nil || (result?.isFinal ?? false) {
        Task { @MainActor in self?.stopLegacy() }
      }
    }
    try startCapture(feeding: nil) { request.append($0) }
  }

  @MainActor
  private func startCapture(feeding format: AVAudioFormat?,
                            forward: @escaping (AVAudioPCMBuffer) -> Void) throws {
    try beginAudioSession()
    let input = engine.inputNode
    let natural = input.outputFormat(forBus: 0)
    guard natural.sampleRate > 0, natural.channelCount > 0 else {
      throw Failure.audio
    }
    let target = format ?? natural
    let shared = natural == target
    let converter = shared ? nil : AVAudioConverter(from: natural, to: target)
    guard shared || converter != nil else {
      throw Failure.format
    }
    input.installTap(onBus: 0, bufferSize: 1024, format: natural) { buffer, _ in
      guard let converter = converter else {
        forward(buffer)
        return
      }
      if let converted = SttPlugin.converted(buffer, with: converter, to: target) {
        forward(converted)
      }
    }
    engine.prepare()
    try engine.start()
  }

  private static func converted(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter,
                                to format: AVAudioFormat) -> AVAudioPCMBuffer? {
    let ratio = format.sampleRate / max(buffer.format.sampleRate, 1)
    let capacity = AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 16
    guard let converted = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: capacity) else {
      return nil
    }
    var taken = false
    var failure: NSError?
    converter.convert(to: converted, error: &failure) { _, status in
      if taken {
        status.pointee = .endOfStream
        return nil
      }
      taken = true
      status.pointee = .haveData
      return buffer
    }
    return converted.frameLength > 0 ? converted : nil
  }

  @MainActor
  private func beginAudioSession() throws {
    let session = AVAudioSession.sharedInstance()
    try session.setCategory(.playAndRecord, mode: .measurement,
                            options: [.defaultToSpeaker, .allowBluetoothA2DP])
    try session.setActive(true, options: .notifyOthersOnDeactivation)
  }

  private func endAudioSession() {
    let session = AVAudioSession.sharedInstance()
    try? session.setCategory(.playback, mode: .default, options: [])
    try? session.setActive(false, options: .notifyOthersOnDeactivation)
  }

  @MainActor
  private func stopCapture() {
    if engine.isRunning {
      engine.stop()
      engine.inputNode.removeTap(onBus: 0)
    }
    endAudioSession()
  }

  @MainActor
  private func stopLegacy() {
    request?.endAudio()
    task?.cancel()
    task = nil
    request = nil
    recognizer = nil
  }

  @MainActor
  private func teardown() {
    modern = nil
    channel = nil
    stopCapture()
    stopLegacy()
  }

  private func reason(_ failure: Error) -> String {
    guard let failure = failure as? Failure else { return "START_FAILED" }
    switch failure {
    case .locale: return "LOCALE_UNSUPPORTED"
    case .assets: return "ASSETS_UNAVAILABLE"
    case .format: return "FORMAT_UNAVAILABLE"
    case .audio: return "AUDIO_UNAVAILABLE"
    case .recognizer: return "RECOGNIZER_UNAVAILABLE"
    }
  }

  private func ensureAuthorized(_ completion: @escaping (Bool) -> Void) {
    func resolveAudio(_ speechOk: Bool) {
      guard speechOk else { completion(false); return }
      switch AVAudioSession.sharedInstance().recordPermission {
      case .granted: completion(true)
      case .denied: completion(false)
      default: AVAudioSession.sharedInstance().requestRecordPermission { completion($0) }
      }
    }
    switch SFSpeechRecognizer.authorizationStatus() {
    case .authorized: resolveAudio(true)
    case .denied, .restricted: completion(false)
    default: SFSpeechRecognizer.requestAuthorization { resolveAudio($0 == .authorized) }
    }
  }

  private func mapSpeech(_ status: SFSpeechRecognizerAuthorizationStatus) -> String {
    switch status {
    case .authorized: return "granted"
    case .denied, .restricted: return "denied"
    default: return "prompt"
    }
  }

  private func mapAudio(_ status: AVAudioSession.RecordPermission) -> String {
    switch status {
    case .granted: return "granted"
    case .denied: return "denied"
    default: return "prompt"
    }
  }
}

@_cdecl("init_plugin_stt")
func initPlugin() -> Plugin {
  return SttPlugin()
}
