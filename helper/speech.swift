// adva-speech: turns one recorded audio file into text with Apple's on-device
// dictation engine (SpeechAnalyzer + DictationTranscriber, macOS 26+), the same
// engine behind keyboard dictation. Usage: adva-speech <audio file> <locale>
// Hint words (names, terms from the Dictionary) arrive on stdin, one per line.
// Prints the text on stdout. Exit codes: 0 ok, 2 bad arguments, 3 language not
// supported by this engine, 1 other error (message on stderr).

import AVFoundation
import Foundation
import Speech

@main
struct AdvaSpeech {
    static func main() async {
        let args = CommandLine.arguments
        guard args.count >= 3 else {
            fputs("usage: adva-speech <file> <locale>\n", stderr)
            exit(2)
        }
        var hints: [String] = []
        while let line = readLine() {
            let t = line.trimmingCharacters(in: .whitespaces)
            if !t.isEmpty { hints.append(t) }
        }
        do {
            let text = try await transcribe(URL(fileURLWithPath: args[1]), locale: args[2], hints: hints)
            print(text)
            exit(0)
        } catch let e as HelperError {
            fputs("\(e.message)\n", stderr)
            exit(e.code)
        } catch {
            fputs("\(error.localizedDescription)\n", stderr)
            exit(1)
        }
    }

    struct HelperError: Error {
        let message: String
        let code: Int32
    }

    static func transcribe(_ url: URL, locale id: String, hints: [String]) async throws -> String {
        guard let locale = await DictationTranscriber.supportedLocale(equivalentTo: Locale(identifier: id)) else {
            throw HelperError(message: "unsupported-locale", code: 3)
        }
        let transcriber = DictationTranscriber(locale: locale, preset: .longDictation)
        // The language model is downloaded once by the system, then works offline.
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
            try await request.downloadAndInstall()
        }
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        if !hints.isEmpty {
            let context = AnalysisContext()
            context.contextualStrings[.general] = Array(hints.prefix(100))
            try? await analyzer.setContext(context)
        }
        let collector = Task { () -> String in
            var out = AttributedString("")
            for try await result in transcriber.results {
                if result.isFinal { out += result.text }
            }
            return String(out.characters)
        }
        let file = try AVAudioFile(forReading: url)
        if let end = try await analyzer.analyzeSequence(from: file) {
            try await analyzer.finalizeAndFinish(through: end)
        } else {
            await analyzer.cancelAndFinishNow()
        }
        let text = try await collector.value
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
