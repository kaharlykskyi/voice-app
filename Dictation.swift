// Dictation API (AssemblyAI) — модель, зроблена саме для диктовки (англійська й російська; української вона не знає).
// Звук іде на сервер уже під час запису (сирий PCM у тілі одного HTTP-запиту), тож після «стоп» текст приходить
// за частку секунди.
// Запис довший за 2 хвилини (ліміт сервера для такого режиму) іде цілим файлом після «стоп».
// Не вдалося — App розпізнає запис файлом (AssemblyAI.swift), диктовка не губиться.
import Foundation

let freeCreditUsd = 50.0                 // AssemblyAI дає новому акаунту один раз; кредити не згорають

/// Чим розпізнано: Dictation чи запасним шляхом — файлом через /v2/transcript.
enum Engine: String {
    case dictation, file

    var title: String { self == .dictation ? "Dictation" : "файлом" }
    /// Ціна AssemblyAI, $ за годину звуку.
    var pricePerHour: Double { self == .dictation ? 0.62 : 0.15 }
    func cost(_ seconds: Double) -> Double { seconds * pricePerHour / 3600 }
}

private let dictationHost = "https://dictation.assemblyai.com"
/// Дослівний текст: їхнє переписування мовною моделлю («fast» — найшвидше) викидає «окей» і подібне, його не беремо.
/// Підказку словника теж не шлемо: на записах вона вписувала терміни туди, де їх не казали; словник діє замінами.
/// Мова — "en" чи "ru" (усе, що не "en", — російська).
private func dictationConfig(_ language: String) -> String {
    let code = language == "en" ? "en" : "ru"
    return #"{"language_codes": [""# + code + #""], "rewrite_mode": "fast", "sample_rate": 16000, "channels": 1}"#
}

/// Скільки чекати цілий файл: довгий запис і вантажиться довше.
func dictationDeadline(_ audioS: Double) -> Double { 8 + audioS / 10 }

private func multipartHead(_ boundary: String, audioType: String, language: String) -> Data {
    Data(("--\(boundary)\r\nContent-Disposition: form-data; name=\"config\"\r\nContent-Type: application/json\r\n\r\n"
        + dictationConfig(language) + "\r\n--\(boundary)\r\nContent-Disposition: form-data; name=\"audio\"; filename=\"voice\"\r\n"
        + "Content-Type: \(audioType)\r\n\r\n").utf8)
}

private func multipartTail(_ boundary: String) -> Data { Data("\r\n--\(boundary)--\r\n".utf8) }

private func dictationRequest(_ path: String, key: String, boundary: String, timeout: Double) -> URLRequest {
    var req = URLRequest(url: URL(string: dictationHost + path)!, timeoutInterval: timeout)
    req.httpMethod = "POST"
    req.setValue(key, forHTTPHeaderField: "Authorization")
    req.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
    return req
}

/// Текст із відповіді або причина, чому його немає.
private func dictationAnswer(_ data: Data?, code: Int, error: Error?) -> (text: String?, why: String?) {
    if let error { return (nil, (error as NSError).localizedDescription) }
    let o = data.flatMap { (try? JSONSerialization.jsonObject(with: $0)) as? [String: Any] }
    guard code == 200, let text = o?["text"] as? String else {
        let msg = (o?["detail"] ?? o?["error"]).map { "\($0)" } ?? ""
        return (nil, "HTTP \(code) \(msg.prefix(200))")
    }
    return (text.trimmingCharacters(in: .whitespacesAndNewlines), nil)
}

/// Готовий запис одним запитом (до 20 хвилин). `language` — "en" чи "ru".
func dictate(_ wav: Data, key: String, language: String, timeout: Double,
             done: @escaping (_ text: String?, _ why: String?) -> Void) {
    let b = "voice-" + UUID().uuidString
    var body = multipartHead(b, audioType: "audio/wav", language: language)
    body.append(wav)
    body.append(multipartTail(b))
    api.uploadTask(with: dictationRequest("/v1/transcribe", key: key, boundary: b, timeout: timeout), from: body) { data, resp, error in
        let a = dictationAnswer(data, code: (resp as? HTTPURLResponse)?.statusCode ?? 0, error: error)
        done(a.text, a.why)
    }.resume()
}

/// Dictation під час запису: один запит на диктовку, тіло — звук, що надходить із мікрофона.
/// Запис іде в чергу `wq` (без блокування: що не влізло в буфер, чекає), відповіді сесії — у `dq`; спільне — під `lock`.
final class LiveDictation: NSObject, URLSessionDataDelegate {
    /// Ліміт сервера для звуку, що надходить під час запису, — 120 с; беремо із запасом.
    static let maxSeconds = 115.0
    let key: String
    let language: String                // "en" чи "ru"

    private let boundary = "voice-" + UUID().uuidString
    private let wq = DispatchQueue(label: "voice.dictation.write")
    private var session: URLSession!
    private var task: URLSessionUploadTask?
    private var input: InputStream?
    private var output: OutputStream?
    private var pending = Data()       // що ще не влізло в потік (лише в wq)
    private var pumping = false
    private var audioBytes = 0
    private var closing = false

    private let lock = NSLock()
    private var code = 0
    private var reply = Data()
    private var answer: (text: String?, why: String?)?
    private var done: ((String?, String?) -> Void)?
    private var overflowed = false

    /// Звук, що прийде до `start()`, чекає в буфері.
    init(key: String, language: String) {
        self.key = key
        self.language = language
        super.init()
        Stream.getBoundStreams(withBufferSize: 1 << 16, inputStream: &input, outputStream: &output)
        output?.open()
        pending = multipartHead(boundary, audioType: "audio/pcm", language: language)
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = Self.maxSeconds + 60     // відповідь — лише після «стоп»; чекання після нього — у finish
        let dq = OperationQueue()
        dq.maxConcurrentOperationCount = 1
        session = URLSession(configuration: c, delegate: self, delegateQueue: dq)
    }

    func start() {
        let t = session.uploadTask(withStreamedRequest: dictationRequest("/v1/transcribe/live", key: key, boundary: boundary,
                                                                         timeout: Self.maxSeconds + 60))
        task = t
        t.resume()
    }

    /// Шматок звуку (16 кГц моно 16 біт) — з потоку мікрофона.
    func feed(_ d: Data) {
        wq.async {
            guard !self.closing, !self.isOverflowed else { return }
            if Double(self.audioBytes + d.count) / Double(wavRate * 2) > Self.maxSeconds {
                self.give(nil, "запис довший за 2 хв", overflow: true)
                self.task?.cancel()                    // обірваний запит не оплачується
                return
            }
            self.audioBytes += d.count
            self.pending.append(d)
            self.pump()
        }
    }

    /// «Стоп»: дослати звук і чекати тексту не довше `timeout` с. `done` — на головному потоці.
    func finish(timeout: Double, _ done: @escaping (_ text: String?, _ why: String?) -> Void) {
        wq.async {
            self.closing = true
            self.pending.append(multipartTail(self.boundary))
            self.pump()
        }
        lock.lock()
        self.done = done
        let ready = answer
        lock.unlock()
        if let a = ready { deliver(a) }
        DispatchQueue.main.asyncAfter(deadline: .now() + timeout) { [weak self] in
            guard let self else { return }
            self.give(nil, "не відповів за \(Int(timeout)) с")
            self.task?.cancel()
        }
    }

    /// Esc, тиша, вихід: текст не потрібен — обірвати (не оплачується).
    func cancel() {
        lock.lock()
        done = nil
        lock.unlock()
        session.invalidateAndCancel()
        wq.async { self.closeOutput() }
    }

    private var isOverflowed: Bool {
        lock.lock()
        defer { lock.unlock() }
        return overflowed
    }

    // MARK: - Запис тіла (лише в wq)

    private func pump() {
        guard let o = output else { pending.removeAll(); return }
        while !pending.isEmpty && o.hasSpaceAvailable {
            let n = pending.withUnsafeBytes { o.write($0.bindMemory(to: UInt8.self).baseAddress!, maxLength: pending.count) }
            if n <= 0 {                                        // потік закрито: запит уже скінчився
                closeOutput()
                return
            }
            pending.removeFirst(n)
        }
        if pending.isEmpty {
            if closing { closeOutput() }
        } else if !pumping {                                   // буфер повний: мережа ще не забрала — трохи згодом
            pumping = true
            wq.asyncAfter(deadline: .now() + 0.02) {
                self.pumping = false
                self.pump()
            }
        }
    }

    private func closeOutput() {
        output?.close()
        output = nil
        pending.removeAll()
    }

    // MARK: - Відповідь

    /// Запам'ятати відповідь (лише першу) і віддати її, якщо «стоп» уже був.
    private func give(_ text: String?, _ why: String?, overflow: Bool = false) {
        lock.lock()
        if overflow { overflowed = true }
        if answer == nil { answer = (text, why) }
        let a = answer!
        let ready = done != nil
        lock.unlock()
        if ready { deliver(a) }
    }

    private func deliver(_ a: (text: String?, why: String?)) {
        lock.lock()
        let d = done
        done = nil
        lock.unlock()
        guard let d else { return }
        DispatchQueue.main.async { d(a.text, a.why) }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, needNewBodyStream completionHandler: @escaping (InputStream?) -> Void) {
        completionHandler(input)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        lock.lock()
        code = (response as? HTTPURLResponse)?.statusCode ?? 0
        lock.unlock()
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        lock.lock()
        reply.append(data)
        lock.unlock()
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        lock.lock()
        let (c, r) = (code, reply)
        lock.unlock()
        let a = dictationAnswer(r, code: c, error: error)
        give(a.text, a.why)
        session.finishTasksAndInvalidate()
        wq.async { self.closeOutput() }
    }
}

// MARK: - Текст

private let fillerPattern = try! NSRegularExpression(pattern: "^(э+(-э+)*|е(-е+)+|эм+|м{2,}|а(-а+)+)$")

/// «Э-э», «эм», «мм», «а-а» — слова-паразити.
private func isFiller(_ w: String) -> Bool {
    let n = w.lowercased().filter { $0.isLetter || $0 == "-" }
    return !n.isEmpty && fillerPattern.firstMatch(in: n, range: NSRange(n.startIndex..., in: n)) != nil
}

private func endsSentence(_ w: String) -> Bool {
    guard let c = w.last(where: { !"»\"')]".contains($0) }) else { return false }
    return ".!?…".contains(c)
}

private func capitalized(_ w: String) -> String {
    guard let i = w.firstIndex(where: \.isLetter) else { return w }
    return w.replacingCharacters(in: i...i, with: String(w[i]).uppercased())
}

/// Прибирає «э-э» і починає кожне речення з великої.
func tidyText(_ s: String) -> String {
    var out: [String] = []
    var start = true
    for w in s.split(whereSeparator: { $0.isWhitespace }).map(String.init) {
        if isFiller(w) {
            // «…язык э-э.» — крапку паразита віддати попередньому слову
            if endsSentence(w), let last = out.last, !endsSentence(last) {
                out[out.count - 1] = last.trimmingCharacters(in: CharacterSet(charactersIn: ",;:")) + "."
                start = true
            }
            continue
        }
        out.append(start ? capitalized(w) : w)
        start = endsSentence(w)
    }
    return out.joined(separator: " ")
}
