// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

typealias JSON = [String: Any]

/// The parts of the state as the core told them last, whatever the order its answers are taken in.
struct Parts {
    private(set) var held: [String: JSON] = [:]
    private var told: [String: Int] = [:]

    /// Takes in the parts of `answer` that no later answer told, and returns those.
    mutating func take(_ answer: JSON) -> JSON {
        let rev = answer["rev"] as? Int ?? 0
        let news = (answer["parts"] as? JSON ?? [:]).filter { told[$0.key, default: 0] <= rev }
        for (name, part) in news { (held[name], told[name]) = (part as? JSON, rev) }
        return news
    }
}
