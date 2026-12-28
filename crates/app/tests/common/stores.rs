// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// Ids of website data stores no earlier run used; the folders WebKit made for them go with this.
pub struct Stores<const N: usize>(pub [String; N]);

impl<const N: usize> Stores<N> {
    pub fn fresh() -> Self {
        Stores(std::array::from_fn(|_| uuid::Uuid::new_v4().to_string()))
    }
}

impl<const N: usize> Drop for Stores<N> {
    fn drop(&mut self) {
        let Some(apps) = std::env::home_dir().and_then(|home| std::fs::read_dir(home.join("Library/WebKit")).ok()) else { return };
        for app in apps.flatten() {
            for uuid in &self.0 {
                std::fs::remove_dir_all(app.path().join("WebsiteDataStore").join(uuid)).ok();
            }
        }
    }
}
