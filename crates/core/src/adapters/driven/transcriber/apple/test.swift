// What of speech.swift can be tried without a recogniser. scripts/speech-mac.sh does it.

import AVFoundation
import Foundation

var wrong = 0

func check(_ name: String, _ isRight: Bool) {
    print(isRight ? "ok     \(name)" : "WRONG  \(name)")
    if !isRight { wrong += 1 }
}

/// All the samples in these, of the first channel.
func floats(_ buffers: [AVAudioPCMBuffer]) -> [Float] {
    buffers.flatMap { one in (0..<Int(one.frameLength)).map { one.floatChannelData![0][$0] } }
}

func data(_ samples: [Int16]) -> Data { samples.withUnsafeBytes { Data($0) } }

func aTextIsTakenApartIntoWords() {
    let heard = words([
        Part(text: "Bom", start: 0.3, end: 0.6), Part(text: " dia,", start: 0.6, end: 1.1),
        Part(text: " gente", start: 1.1, end: 1.7), Part(text: ".", start: 1.7, end: 1.7),
        Part(text: " ", start: 1.7, end: 1.7), Part(text: "Hoje nós", start: 2, end: 2.8),
    ])
    let expected = [
        Word(start: 300, end: 600, text: "Bom"), Word(start: 700, end: 1100, text: "dia,"),
        Word(start: 1200, end: 1700, text: "gente."), Word(start: 2000, end: 2400, text: "Hoje"),
        Word(start: 2500, end: 2800, text: "nós"),
    ]
    check("the words of a text, each at its time", heard == expected)
    check("no words", words([]).isEmpty && words([Part(text: "  ", start: 0, end: 1)]).isEmpty)
}

func theSoundIsTheSameInAnotherForm() throws {
    // Two and a half seconds, so that the last buffer is not full.
    let samples = (0..<40_000).map { Int16(($0 * 37) % 20_001 - 10_000) }
    let same = try buffers(data(samples), as: sent)
    let back = same.flatMap { one in (0..<Int(one.frameLength)).map { one.int16ChannelData![0][$0] } }
    check("a second at a time", same.map(\.frameLength) == [16_000, 16_000, 8_000])
    check("the same samples", back == samples)
    check("nothing out of nothing", try buffers(Data(), as: sent).isEmpty)

    let tone = (0..<40_000).map { Int16(12_000 * sin(2 * Double.pi * 440 * Double($0) / 16_000)) }
    let other = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false)!
    let toned = floats(try buffers(data(tone), as: other))
    let crossings = zip(toned, toned.dropFirst()).filter { ($0 < 0) != ($1 < 0) }.count
    let loudest = toned.map(abs).max() ?? 0
    check("three times as many samples: \(toned.count)", abs(toned.count - 120_000) < 200)
    check("the same tone: \(crossings) crossings", abs(crossings - 2200) < 10)
    check("as loud as it was: \(loudest)", abs(loudest - 12_000 / 32_768) < 0.02)
}

func theAppLearnsWhyItWentWrong() {
    let noNetwork = NSError(domain: NSURLErrorDomain, code: NSURLErrorNotConnectedToInternet)
    let because = NSError(domain: "a", code: 1, userInfo: [NSUnderlyingErrorKey: noNetwork])
    check("no network", code(noNetwork) == offline && code(because) == offline)
    let noRoom = NSError(domain: NSPOSIXErrorDomain, code: Int(ENOSPC))
    check("no room", code(noRoom) == diskFull && code(CocoaError(.fileWriteOutOfSpace)) == diskFull)
    let others: [Error] = [Broken(description: "x"), NSError(domain: NSPOSIXErrorDomain, code: Int(ENOENT))]
    check("something else", others.allSatisfy { code($0) == 1 })
}

@main
struct Test {
    static func main() throws {
        aTextIsTakenApartIntoWords()
        try theSoundIsTheSameInAnotherForm()
        theAppLearnsWhyItWentWrong()
        exit(wrong == 0 ? 0 : 1)
    }
}
