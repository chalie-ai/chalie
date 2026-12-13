import AVFoundation
import Speech

public enum DictationFailure: String, Error {
  case permissionDenied = "PERMISSION_DENIED"
  case localeUnsupported = "LOCALE_UNSUPPORTED"
  case assetsUnavailable = "ASSETS_UNAVAILABLE"
  case formatUnavailable = "FORMAT_UNAVAILABLE"
  case audioUnavailable = "AUDIO_UNAVAILABLE"
  case recognizerUnavailable = "RECOGNIZER_UNAVAILABLE"
  case startFailed = "START_FAILED"

  public static func code(_ error: Error) -> String {
    (error as? DictationFailure ?? .startFailed).rawValue
  }
}

public struct DictationUpdate: Encodable, Sendable {
  public let text: String?
  public let level: Float?
}

public typealias DictationSink = @Sendable (DictationUpdate) -> Void

struct Transcript {
  private var settled = ""
  private var pending = ""

  var whole: String { Transcript.joined(settled, pending) }

  mutating func update(_ spoken: String, final: Bool) {
    if final {
      settled = Transcript.joined(settled, spoken)
      pending = ""
    } else {
      pending = spoken
    }
  }

  mutating func settle() {
    update(pending, final: true)
  }

  private static func joined(_ settled: String, _ pending: String) -> String {
    [settled, pending].filter { !$0.isEmpty }.joined(separator: " ")
  }
}

protocol Recognition {
  func capture(_ buffer: AVAudioPCMBuffer)
  func end() async -> String
}

@available(iOS 26.0, macOS 26.0, *)
actor ModernRecognition: Recognition {
  private let sink: DictationSink
  private let transcriber: SpeechTranscriber
  private let analyzer: SpeechAnalyzer
  private let inputs: AsyncStream<AnalyzerInput>
  private let feed: AsyncStream<AnalyzerInput>.Continuation
  private var transcript = Transcript()
  private var listener: Task<Void, Never>?

  static func make(_ sink: @escaping DictationSink) async throws -> (ModernRecognition, AVAudioFormat) {
    guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current) else {
      throw DictationFailure.localeUnsupported
    }
    let transcriber = SpeechTranscriber(
      locale: locale,
      transcriptionOptions: [],
      reportingOptions: [.volatileResults],
      attributeOptions: [])
    let modules: [any SpeechModule] = [transcriber]
    if await AssetInventory.status(forModules: modules) != .installed {
      guard let install = try? await AssetInventory.assetInstallationRequest(supporting: modules) else {
        throw DictationFailure.assetsUnavailable
      }
      do {
        try await install.downloadAndInstall()
      } catch {
        throw DictationFailure.assetsUnavailable
      }
    }
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: modules) else {
      throw DictationFailure.formatUnavailable
    }
    let recognition = ModernRecognition(
      sink: sink, transcriber: transcriber, analyzer: SpeechAnalyzer(modules: modules))
    return (recognition, format)
  }

  private init(sink: @escaping DictationSink, transcriber: SpeechTranscriber, analyzer: SpeechAnalyzer) {
    self.sink = sink
    self.transcriber = transcriber
    self.analyzer = analyzer
    let made = AsyncStream.makeStream(of: AnalyzerInput.self)
    self.inputs = made.stream
    self.feed = made.continuation
  }

  nonisolated func capture(_ buffer: AVAudioPCMBuffer) {
    feed.yield(AnalyzerInput(buffer: buffer))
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
    let analyzer = self.analyzer
    let inputs = self.inputs
    Task {
      try? await analyzer.start(inputSequence: inputs)
    }
  }

  func end() async -> String {
    feed.finish()
    try? await analyzer.finalizeAndFinishThroughEndOfInput()
    if let listener = listener {
      await ModernRecognition.untilSettled(listener)
    }
    return transcript.whole
  }

  private func accept(_ result: SpeechTranscriber.Result) {
    let spoken = String(result.text.characters).trimmingCharacters(in: .whitespacesAndNewlines)
    transcript.update(spoken, final: result.isFinal)
    sink(DictationUpdate(text: transcript.whole, level: nil))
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

final class LegacyRecognition: Recognition, @unchecked Sendable {
  private let recognizer: SFSpeechRecognizer
  private let sink: DictationSink
  private let lock = NSRecursiveLock()
  private var request: SFSpeechAudioBufferRecognitionRequest?
  private var task: SFSpeechRecognitionTask?
  private var transcript = Transcript()
  private var ended = false

  init(_ sink: @escaping DictationSink) throws {
    guard let recognizer = SFSpeechRecognizer(), recognizer.isAvailable else {
      throw DictationFailure.recognizerUnavailable
    }
    guard recognizer.supportsOnDeviceRecognition else {
      throw DictationFailure.localeUnsupported
    }
    self.recognizer = recognizer
    self.sink = sink
  }

  func begin() {
    lock.lock()
    defer { lock.unlock() }
    guard !ended else { return }
    let request = SFSpeechAudioBufferRecognitionRequest()
    request.shouldReportPartialResults = true
    request.requiresOnDeviceRecognition = true
    self.request = request
    task = recognizer.recognitionTask(with: request) { [weak self] result, error in
      self?.receive(result, error, from: request)
    }
  }

  func capture(_ buffer: AVAudioPCMBuffer) {
    lock.lock()
    let request = self.request
    lock.unlock()
    request?.append(buffer)
  }

  func end() async -> String {
    finish()
  }

  private func finish() -> String {
    lock.lock()
    ended = true
    let request = self.request
    let task = self.task
    self.request = nil
    self.task = nil
    transcript.settle()
    let whole = transcript.whole
    lock.unlock()
    request?.endAudio()
    task?.cancel()
    return whole
  }

  private func receive(_ result: SFSpeechRecognitionResult?, _ error: Error?,
                       from request: SFSpeechAudioBufferRecognitionRequest) {
    lock.lock()
    guard request === self.request else {
      lock.unlock()
      return
    }
    let final = result?.isFinal ?? false
    if let result = result {
      transcript.update(result.bestTranscription.formattedString, final: final)
    } else if error != nil {
      transcript.settle()
    }
    let whole = transcript.whole
    let restart = final || error != nil
    lock.unlock()
    if result != nil {
      sink(DictationUpdate(text: whole, level: nil))
    }
    if restart {
      begin()
    }
  }
}

@MainActor
public final class Dictation {
  public static let shared = Dictation()

  private let engine = AVAudioEngine()
  private var recognition: Recognition?

  private init() {}

  public func start(_ sink: @escaping DictationSink) async throws {
    _ = await stop()
    guard await Dictation.authorized() else {
      throw DictationFailure.permissionDenied
    }
    do {
      if #available(iOS 26.0, macOS 26.0, *) {
        let (modern, format) = try await ModernRecognition.make(sink)
        try startCapture(feeding: format, sink: sink) { modern.capture($0) }
        recognition = modern
        await modern.begin()
      } else {
        let legacy = try LegacyRecognition(sink)
        try startCapture(feeding: nil, sink: sink) { legacy.capture($0) }
        recognition = legacy
        legacy.begin()
      }
    } catch {
      recognition = nil
      stopCapture()
      throw error
    }
  }

  public func stop() async -> String {
    let recognition = self.recognition
    self.recognition = nil
    stopCapture()
    guard let recognition = recognition else { return "" }
    return await recognition.end()
  }

  private func startCapture(feeding format: AVAudioFormat?, sink: @escaping DictationSink,
                            forward: @escaping (AVAudioPCMBuffer) -> Void) throws {
    #if os(iOS)
    try Dictation.beginAudioSession()
    #endif
    let input = engine.inputNode
    let natural = input.outputFormat(forBus: 0)
    guard natural.sampleRate > 0, natural.channelCount > 0 else {
      throw DictationFailure.audioUnavailable
    }
    let target = format ?? natural
    let converter = target == natural ? nil : AVAudioConverter(from: natural, to: target)
    guard target == natural || converter != nil else {
      throw DictationFailure.formatUnavailable
    }
    input.installTap(onBus: 0, bufferSize: 1024, format: natural,
                     block: Dictation.tap(converter: converter, target: target, sink: sink, forward: forward))
    engine.prepare()
    do {
      try engine.start()
    } catch {
      input.removeTap(onBus: 0)
      throw DictationFailure.audioUnavailable
    }
  }

  private func stopCapture() {
    if engine.isRunning {
      engine.stop()
      engine.inputNode.removeTap(onBus: 0)
    }
    #if os(iOS)
    Dictation.endAudioSession()
    #endif
  }

  private nonisolated static func tap(converter: AVAudioConverter?, target: AVAudioFormat,
                                      sink: @escaping DictationSink,
                                      forward: @escaping (AVAudioPCMBuffer) -> Void) -> AVAudioNodeTapBlock {
    return { buffer, _ in
      sink(DictationUpdate(text: nil, level: Dictation.level(of: buffer)))
      guard let converter = converter else {
        forward(buffer)
        return
      }
      if let converted = Dictation.converted(buffer, with: converter, to: target) {
        forward(converted)
      }
    }
  }

  private nonisolated static func level(of buffer: AVAudioPCMBuffer) -> Float {
    guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
    let count = Int(buffer.frameLength)
    var power: Float = 0
    for index in 0..<count {
      power += samples[index] * samples[index]
    }
    let decibels = 20 * log10(max((power / Float(count)).squareRoot(), 0.000_01))
    return min(max((decibels + 50) / 50, 0), 1)
  }

  private nonisolated static func converted(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter,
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
        status.pointee = .noDataNow
        return nil
      }
      taken = true
      status.pointee = .haveData
      return buffer
    }
    return converted.frameLength > 0 ? converted : nil
  }

  private nonisolated static func authorized() async -> Bool {
    let speech: Bool = await withCheckedContinuation { done in
      switch SFSpeechRecognizer.authorizationStatus() {
      case .authorized:
        done.resume(returning: true)
      case .notDetermined:
        SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0 == .authorized) }
      default:
        done.resume(returning: false)
      }
    }
    guard speech else { return false }
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .authorized:
      return true
    case .notDetermined:
      return await AVCaptureDevice.requestAccess(for: .audio)
    default:
      return false
    }
  }

  #if os(iOS)
  private static func beginAudioSession() throws {
    let session = AVAudioSession.sharedInstance()
    try session.setCategory(.playAndRecord, mode: .measurement,
                            options: [.defaultToSpeaker, .allowBluetoothA2DP])
    try session.setActive(true, options: .notifyOthersOnDeactivation)
  }

  private static func endAudioSession() {
    let session = AVAudioSession.sharedInstance()
    try? session.setCategory(.playback, mode: .default, options: [])
    try? session.setActive(false, options: .notifyOthersOnDeactivation)
  }
  #endif
}
