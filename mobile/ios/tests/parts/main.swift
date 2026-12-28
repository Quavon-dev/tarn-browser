// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

private func answer(_ rev: Int, _ parts: JSON) -> JSON { ["rev": rev, "parts": parts] }

var parts = Parts()
precondition(parts.take(answer(1, ["bar": ["at": 1], "views": [1]])).count == 2)
precondition(parts.take(answer(3, ["bar": ["at": 3], "views": [3]])).count == 2)
let late = parts.take(answer(2, ["bar": ["at": 2], "tabs": ["at": 2], "views": [2]]))
precondition(Array(late.keys) == ["tabs"], "only what no later answer told")
precondition(parts.held["bar"]?["at"] as? Int == 3, "the newer part stays")
precondition(parts.held["tabs"]?["at"] as? Int == 2, "a part told only once is not lost")
precondition(parts.take(answer(3, ["bar": ["at": 4]])).count == 1)
