// What the app asks macOS's own recogniser for, which answers only Swift. `mod.rs` tells how this is started, and what
// it says.

import AVFoundation
import Foundation
import Speech

/// It ends with these two when there is no network and when there is no room, and with 1 for everything else.
let offline: Int32 = 3
let diskFull: Int32 = 4

/// What the app sends: 16,000 samples a second.
let sent = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!

struct Word: Encodable, Equatable {
    /// In milliseconds from where the piece begins.
    let start: Int
    var end: Int
    var text: String
}

struct Answer: Encodable {
    let words: [Word]
}

struct Broken: Error, CustomStringConvertible {
    let description: String
}

/// Some of a text, and from when to when it was said, in seconds.
struct Part {
    let text: String
    let start: Double
    let end: Double
}

func say(_ line: String) {
    FileHandle.standardOutput.write(Data((line + "\n").utf8))
}

/// So many bytes of what the app sends. `nil` when it sends no more.
func take(_ count: Int) -> Data? {
    var data = Data()
    while data.count < count {
        let more = FileHandle.standardInput.readData(ofLength: count - data.count)
        if more.isEmpty { return nil }
        data.append(more)
    }
    return data
}

/// How many samples there are comes first, and then all of them.
func nextPiece() -> Data? {
    guard let head = take(4) else { return nil }
    let count = head.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(as: UInt32.self)) }
    return take(Int(count) * 2)
}

/// The words of a text. A part of it can be a piece of a word, or several words. Each letter has as much of its part's
/// time as the others.
func words(_ parts: [Part]) -> [Word] {
    var words: [Word] = []
    var isInWord = false
    for part in parts {
        let each = (part.end - part.start) / Double(max(part.text.count, 1))
        let at = { (letters: Int) in Int(((part.start + each * Double(letters)) * 1000).rounded()) }
        for (i, letter) in part.text.enumerated() {
            if letter.isWhitespace {
                isInWord = false
            } else if isInWord {
                words[words.count - 1].text.append(letter)
                words[words.count - 1].end = at(i + 1)
            } else {
                words.append(Word(start: at(i), end: at(i + 1), text: String(letter)))
                isInWord = true
            }
        }
    }
    return words
}

/// The samples of a piece in the form that the recogniser wants, a second at a time as if they came from a microphone.
func buffers(_ samples: Data, as format: AVAudioFormat) throws -> [AVAudioPCMBuffer] {
    let count = AVAudioFrameCount(samples.count / 2)
    guard count > 0 else { return [] }
    guard let whole = AVAudioPCMBuffer(pcmFormat: sent, frameCapacity: count),
        let converter = AVAudioConverter(from: sent, to: format)
    else { throw Broken(description: "the sound cannot be made into \(format)") }
    whole.frameLength = count
    samples.copyBytes(to: UnsafeMutableRawBufferPointer(start: whole.int16ChannelData![0], count: Int(count) * 2))
    var buffers: [AVAudioPCMBuffer] = []
    var isGiven = false
    while true {
        guard let next = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(format.sampleRate)) else {
            throw Broken(description: "there is no room for the sound")
        }
        var error: NSError?
        let status = converter.convert(to: next, error: &error) { _, status in
            status.pointee = isGiven ? .endOfStream : .haveData
            defer { isGiven = true }
            return isGiven ? nil : whole
        }
        if let error { throw error }
        if next.frameLength > 0 { buffers.append(next) }
        if status != .haveData { return buffers }
    }
}

@available(macOS 26.0, *)
func transcriber(_ locale: Locale) -> SpeechTranscriber {
    SpeechTranscriber(
        locale: locale, transcriptionOptions: [], reportingOptions: [], attributeOptions: [.audioTimeRange])
}

/// The one of its languages that this is.
@available(macOS 26.0, *)
func known(_ language: String) async throws -> Locale {
    guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: language)) else {
        throw Broken(description: "macOS does not know the language \(language)")
    }
    return locale
}

func about(_ language: String) async -> String {
    guard #available(macOS 26.0, *) else { return "system" }
    guard SpeechTranscriber.isAvailable else { return "computer" }
    guard let locale = try? await known(language) else { return "language" }
    switch await AssetInventory.status(forModules: [transcriber(locale)]) {
    case .installed: return "ready"
    case .unsupported: return "language"
    default: return "lacks"
    }
}

/// Gets what the language needs, unless it is here. `tell` hears how much there is of it, in hundredths.
@available(macOS 26.0, *)
func fetch(_ locale: Locale, tell: @escaping @Sendable (Int) -> Void) async throws {
    // macOS keeps a few languages for each app, and no other one while there are so many.
    let kept = await AssetInventory.reservedLocales
    let isKept = kept.contains { $0.identifier(.bcp47) == locale.identifier(.bcp47) }
    if !isKept, kept.count >= AssetInventory.maximumReservedLocales, let other = kept.first {
        await AssetInventory.release(reservedLocale: other)
    }
    guard let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber(locale)]) else {
        return
    }
    let progress = request.progress
    let telling = Task {
        while !Task.isCancelled {
            tell(Int(progress.fractionCompleted * 100))
            try await Task.sleep(nanoseconds: 500_000_000)
        }
    }
    defer { telling.cancel() }
    try await request.downloadAndInstall()
}

@available(macOS 26.0, *)
func hear(_ samples: Data, _ locale: Locale) async throws -> [Word] {
    let transcriber = transcriber(locale)
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else {
        throw Broken(description: "macOS has no form of sound for \(locale.identifier)")
    }
    // The model stays from one piece to the next.
    let options = SpeechAnalyzer.Options(priority: .utility, modelRetention: .processLifetime)
    let analyzer = SpeechAnalyzer(modules: [transcriber], options: options)
    let hearing = Task {
        var parts: [Part] = []
        // Guesses that may still change are not asked for, so whatever comes stays.
        for try await result in transcriber.results {
            for run in result.text.runs {
                let before = parts.last?.end ?? 0
                let (start, end) = (run.audioTimeRange?.start.seconds, run.audioTimeRange?.end.seconds)
                let text = String(result.text[run.range].characters)
                parts.append(Part(text: text, start: start ?? before, end: end ?? start ?? before))
            }
            // Two sentences do not always have a space between them.
            let end = parts.last?.end ?? 0
            parts.append(Part(text: " ", start: end, end: end))
        }
        return parts
    }
    let (inputs, input) = AsyncStream.makeStream(of: AnalyzerInput.self)
    for buffer in try buffers(samples, as: format) { input.yield(AnalyzerInput(buffer: buffer)) }
    input.finish()
    if let last = try await analyzer.analyzeSequence(inputs) {
        try await analyzer.finalizeAndFinish(through: last)
    } else {
        await analyzer.cancelAndFinishNow()
    }
    return words(try await hearing.value)
}

func run(_ what: String, _ language: String) async throws {
    if what == "about" { return say(await about(language)) }
    guard #available(macOS 26.0, *) else { throw Broken(description: "it needs macOS 26") }
    let locale = try await known(language)
    switch what {
    case "fetch":
        try await fetch(locale) { say("\($0)") }
    case "words":
        // macOS may have thrown it away.
        try await fetch(locale) { _ in }
        while let samples = nextPiece() {
            let answer = Answer(words: try await hear(samples, locale))
            say(String(decoding: try JSONEncoder().encode(answer), as: UTF8.self))
        }
    default:
        throw Broken(description: "\(what) means nothing here")
    }
}

/// What the app has to know of why it went wrong. That can be the reason of a reason.
func code(_ error: Error) -> Int32 {
    var reason: NSError? = error as NSError
    while let its = reason {
        if its.domain == NSURLErrorDomain { return offline }
        let isFull = [(NSPOSIXErrorDomain, Int(ENOSPC)), (NSCocoaErrorDomain, NSFileWriteOutOfSpaceError)]
        if isFull.contains(where: { $0 == (its.domain, its.code) }) { return diskFull }
        reason = its.userInfo[NSUnderlyingErrorKey] as? NSError
    }
    return 1
}

@main
struct Main {
    static func main() async {
        let given = CommandLine.arguments.dropFirst()
        do {
            guard given.count == 2, let what = given.first, let language = given.last else {
                throw Broken(description: "kikimimi-speech about|fetch|words <language>")
            }
            try await run(what, language)
        } catch {
            // The app looks at the last line.
            let said = "\(error)".replacingOccurrences(of: "\n", with: " ")
            FileHandle.standardError.write(Data((said + "\n").utf8))
            exit(code(error))
        }
    }
}
