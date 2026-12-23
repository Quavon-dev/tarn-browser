//! What the shell's fields and the page's menu ask of the profile's snippets; a private space has
//! none.

use rune::TextEdit;
use store::Id;

use crate::state::State;

/// The profile's snippets by name, each with its id.
pub fn snippet_items(s: &State) -> Vec<(Id, String)> {
    s.core.snippets(s.model.profile()).iter().map(|sn| (sn.id, sn.name.clone())).collect()
}

/// The text a snippet inserts.
pub fn snippet_text(s: &State, id: Id) -> Option<String> {
    s.core.snippets(s.model.profile()).iter().find(|sn| sn.id == id).map(|sn| sn.body.clone())
}

impl State {
    /// Puts a snippet in place of the `;name` just typed at the end of one of the shell's fields.
    pub fn expand_snippet(&mut self, field: fn(&mut State) -> Option<&mut TextEdit>) {
        let Some(typed) = field(self).filter(|e| e.focus == e.text.len() && e.anchor == e.focus).map(|e| e.text.to_string()) else { return };
        if let Some(text) = self.core.expand_snippet(self.model.profile(), &typed)
            && let Some(edit) = field(self)
        {
            let end = text.len();
            edit.text = text;
            edit.set_selection(end, end);
        }
    }
}
