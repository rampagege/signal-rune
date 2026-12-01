// sr-ai: sr's on-device AI helper (macOS 26+): Apple's on-device language model and speech
// transcriber, which have Swift APIs only. sr starts it for one job and it exits:
//
//   sr-ai status                    {"model":"available"|"<why not>","speech":["zh_CN",…]}
//   sr-ai transcribe <file> <locale|auto>  {"text":"…","locale":"zh_CN","confidence":0.9}
//   sr-ai summarize                 stdin {"instructions":"…","prompt":"…"} →
//                                   stdout {"points":[{"text":"…","message":3},…]}
//
// Errors go to stderr with exit status 1. Nothing leaves the Mac.

import Foundation
import FoundationModels
import Speech
import AVFoundation

func fail(_ message: String) -> Never {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(1)
}

func printJSON(_ object: Any) {
    guard let data = try? JSONSerialization.data(withJSONObject: object), let text = String(data: data, encoding: .utf8) else { fail("json") }
    print(text)
}

@Generable
struct Point {
    @Guide(description: "One key point, in one short sentence")
    var text: String
    @Guide(description: "The number of the message this point comes from")
    var message: Int
}

@Generable
struct Summary {
    @Guide(description: "The key points, most important first", .count(1...6))
    var points: [Point]
}

func status() async {
    let model = SystemLanguageModel.default
    let why: String
    switch model.availability {
    case .available: why = "available"
    case .unavailable(let reason): why = "\(reason)"
    }
    let installed = await SpeechTranscriber.installedLocales.map { $0.identifier }
    printJSON(["model": why, "speech": installed])
}

/// One pass in one language: the words, and how sure the recognizer was of them (mean
/// confidence over the words it gave, 0 when it gave none).
func transcribeOnce(path: String, locale found: Locale) async throws -> (String, Double) {
    let transcriber = SpeechTranscriber(locale: found, transcriptionOptions: [], reportingOptions: [], attributeOptions: [.transcriptionConfidence])
    // The language's model, if it isn't on this Mac yet (a one-time download by macOS).
    if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
        try await request.downloadAndInstall()
    }
    let analyzer = SpeechAnalyzer(modules: [transcriber])
    let file = try AVAudioFile(forReading: URL(fileURLWithPath: path))
    async let heard: (String, Double, Int) = {
        var text = ""
        var sum = 0.0
        var count = 0
        for try await result in transcriber.results {
            text += String(result.text.characters)
            for run in result.text.runs {
                if let c = run.transcriptionConfidence {
                    sum += c
                    count += 1
                }
            }
        }
        return (text, sum, count)
    }()
    if let last = try await analyzer.analyzeSequence(from: file) {
        try await analyzer.finalizeAndFinish(through: last)
    } else {
        await analyzer.cancelAndFinishNow()
    }
    let (text, sum, count) = try await heard
    return (text.trimmingCharacters(in: .whitespacesAndNewlines), count > 0 ? sum / Double(count) : 0)
}

/// The words of a voice message. `auto`: in the languages this Mac's person reads (their first
/// two) and English, whichever the recognizer is surest of; a voice message's language isn't
/// the app's. Prints {"text","locale","confidence"}.
func transcribe(path: String, locale: String) async throws {
    var wanted: [String] = []
    if locale == "auto" {
        wanted = Array(Locale.preferredLanguages.prefix(2)) + ["en-US"]
    } else {
        wanted = [locale]
    }
    var tried = Set<String>()
    var best: (String, String, Double)? = nil
    for want in wanted {
        guard let found = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: want)) else { continue }
        // One pass per language (zh-CN and zh-TW hear the same speech).
        let language = found.language.languageCode?.identifier ?? found.identifier
        if tried.contains(language) { continue }
        tried.insert(language)
        let (text, confidence) = try await transcribeOnce(path: path, locale: found)
        if best == nil || confidence > best!.2 {
            best = (text, found.identifier, confidence)
        }
    }
    guard let (text, chosen, confidence) = best else { fail("no speech model for \(wanted)") }
    printJSON(["text": text, "locale": chosen, "confidence": confidence])
}

func summarize() async throws {
    let input = FileHandle.standardInput.readDataToEndOfFile()
    guard let job = try JSONSerialization.jsonObject(with: input) as? [String: String], let prompt = job["prompt"] else { fail("bad input") }
    guard case .available = SystemLanguageModel.default.availability else { fail("model unavailable") }
    let session = LanguageModelSession(instructions: job["instructions"] ?? "")
    let response = try await session.respond(to: prompt, generating: Summary.self)
    printJSON(["points": response.content.points.map { ["text": $0.text, "message": $0.message] as [String: Any] }])
}

let args = CommandLine.arguments
let done = DispatchSemaphore(value: 0)
Task {
    do {
        switch args.count > 1 ? args[1] : "" {
        case "status": await status()
        case "transcribe" where args.count > 3: try await transcribe(path: args[2], locale: args[3])
        case "summarize": try await summarize()
        default: fail("usage: sr-ai status | transcribe <file> <locale> | summarize")
        }
    } catch {
        fail("\(error)")
    }
    done.signal()
}
done.wait()
