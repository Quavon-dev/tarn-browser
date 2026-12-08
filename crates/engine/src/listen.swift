// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import AVFoundation
import Foundation
import Speech

public typealias Heard = @convention(c) (UnsafeMutableRawPointer?, Int32, UnsafePointer<CChar>) -> Void

private let TEXT: Int32 = 0
private let ENDED: Int32 = 1
private let UNAVAILABLE: Int32 = 2
private let DENIED: Int32 = 3
private let FAILED: Int32 = 4
private let LIMIT: TimeInterval = 30
private let LAST_TEXT_WAIT: TimeInterval = 2

private let queue = DispatchQueue(label: "tarn.speech")
private var current: Listener?

/// Listens with the device's own recogniser until `tarn_listen_stop` or 30 seconds. `heard` gets
/// the text so far (0) any number of times, then exactly one final report: ended (1), no
/// on-device recogniser (2), refused (3) or failed (4). Audio stays in memory and goes only to
/// the on-device recogniser.
@_cdecl("tarn_listen_start")
public func tarnListenStart(_ context: UnsafeMutableRawPointer?, _ heard: Heard) {
    let listener = Listener(UInt(bitPattern: context), heard)
    queue.async {
        current?.finish(ENDED)
        current = listener
        listener.authorize()
    }
}

@_cdecl("tarn_listen_stop")
public func tarnListenStop() {
    queue.async { current?.stop() }
}

private final class Listener {
    let context: UInt
    let heard: Heard
    let engine = AVAudioEngine()
    var request: SFSpeechAudioBufferRecognitionRequest?
    var task: SFSpeechRecognitionTask?
    var text = ""
    var stopped = false
    var done = false

    init(_ context: UInt, _ heard: Heard) {
        self.context = context
        self.heard = heard
    }

    func authorize() {
        let info = Bundle.main.infoDictionary ?? [:]
        guard info["NSSpeechRecognitionUsageDescription"] != nil, info["NSMicrophoneUsageDescription"] != nil else { return finish(UNAVAILABLE) }
        SFSpeechRecognizer.requestAuthorization { status in
            queue.async {
                guard status == .authorized else { return self.finish(DENIED) }
                self.askMicrophone { granted in queue.async { granted ? self.begin() : self.finish(DENIED) } }
            }
        }
    }

    func askMicrophone(_ answer: @escaping (Bool) -> Void) {
        #if os(iOS)
        AVAudioApplication.requestRecordPermission(completionHandler: answer)
        #else
        AVCaptureDevice.requestAccess(for: .audio, completionHandler: answer)
        #endif
    }

    func begin() {
        if done { return }
        if stopped { return finish(ENDED) }
        guard let recognizer = SFSpeechRecognizer(), recognizer.isAvailable, recognizer.supportsOnDeviceRecognition else { return finish(UNAVAILABLE) }
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        self.request = request
        do {
            #if os(iOS)
            try AVAudioSession.sharedInstance().setCategory(.record, mode: .measurement, options: .duckOthers)
            try AVAudioSession.sharedInstance().setActive(true, options: .notifyOthersOnDeactivation)
            #endif
            let input = engine.inputNode
            let format = input.outputFormat(forBus: 0)
            guard format.sampleRate > 0, format.channelCount > 0 else { return finish(FAILED) }
            input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in request.append(buffer) }
            engine.prepare()
            try engine.start()
        } catch {
            return finish(FAILED)
        }
        task = recognizer.recognitionTask(with: request) { result, error in
            queue.async {
                if let result {
                    self.text = result.bestTranscription.formattedString
                    self.report(TEXT)
                    if result.isFinal { self.finish(ENDED) }
                } else if error != nil {
                    self.finish(self.stopped || !self.text.isEmpty ? ENDED : FAILED)
                }
            }
        }
        queue.asyncAfter(deadline: .now() + LIMIT) { self.stop() }
    }

    func stop() {
        if stopped || done { return }
        stopped = true
        guard request != nil else { return }
        silence()
        request?.endAudio()
        queue.asyncAfter(deadline: .now() + LAST_TEXT_WAIT) { self.finish(ENDED) }
    }

    func silence() {
        if engine.isRunning { engine.stop() }
        engine.inputNode.removeTap(onBus: 0)
    }

    func finish(_ kind: Int32) {
        if done { return }
        done = true
        if request != nil { silence() }
        task?.cancel()
        task = nil
        request = nil
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
        report(kind)
        if current === self { current = nil }
    }

    func report(_ kind: Int32) {
        if done && kind == TEXT { return }
        text.withCString { heard(UnsafeMutableRawPointer(bitPattern: context), kind, $0) }
    }
}
