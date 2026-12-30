use crate::{actions::Action, http::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub pages: Vec<Page>,
    pub bg: String,
    pub gap: i32,
    pub radius: i32,
    // Seconds after a matched app closes before returning to the first page (0 = never).
    #[serde(default = "default_return_delay")]
    pub return_delay: u32,
}
fn default_return_delay() -> u32 {
    5
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub items: Vec<Item>,
    #[serde(default)]
    pub app: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub tint: String,
    #[serde(default)]
    pub image: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|x| x.is_ascii_alphanumeric() || x == b'-' || x == b'_')
}
fn color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
impl Deck {
    pub fn starter() -> Self {
        serde_json::from_str(include_str!("../default.json")).expect("invalid built-in deck")
    }

    pub fn from_saved(bytes: &[u8]) -> io::Result<Self> {
        let mut deck: Self = serde_json::from_slice(bytes)?;
        deck.validate()?;
        // These are SHA-256 digests of the serialized Page structs from v0.2.0.
        // Never clear a page based on its name or the number of buttons alone.
        let legacy = [
            (
                "기본",
                "e5108e6bc9e64e5fdd3fd9cf2f2045bfa102659680d9d23f50521672d0787844",
            ),
            (
                "게임",
                "d0363f53ebe0ee34309245a64b386f432c6b52b1cf8c3496f3ce43f8075d730c",
            ),
            (
                "작업",
                "6c4d88932999a81afdbe533844804e323ea02007ec32b8c58d87ad307546e714",
            ),
        ];
        let mut replacements = Vec::new();
        for (i, (page, (name, hash))) in deck.pages.iter().zip(legacy).enumerate() {
            if page.name != name
                || page.id != format!("page{i}")
                || page.items.len() != 31
                || page.items.iter().any(|t| !t.image.is_empty())
            {
                continue;
            }
            // Account for the media labels and icon shipped with v0.1.0.
            let mut candidate = page.clone();
            if candidate.items[1].label == "미디어" {
                candidate.items[1].label = "재생 제어".into();
            }
            let photo = &mut candidate.items[2];
            if photo.icon == "Image" && matches!(photo.label.as_str(), "사진" | "미디어") {
                photo.label = "미디어".into();
                photo.icon = "Video".into();
            }
            if crate::link::digest(&serde_json::to_vec(&candidate)?) == hash {
                replacements.push(i);
            }
        }
        if !replacements.is_empty() {
            let starter = Self::starter();
            for (i, (page, (old_name, _))) in deck.pages.iter_mut().zip(legacy).enumerate() {
                if replacements.contains(&i) {
                    *page = starter.pages[i].clone();
                } else if page.id == starter.pages[i].id && page.name == old_name {
                    page.name = starter.pages[i].name.clone();
                }
            }
        }
        Ok(deck)
    }

    pub fn validate(&self) -> io::Result<()> {
        if !color(&self.bg)
            || !(0..=24).contains(&self.gap)
            || !(0..=42).contains(&self.radius)
            || self.return_delay > 120
            || !(1..=16).contains(&self.pages.len())
        {
            return Err(invalid("Revisa la configuración del deck."));
        }
        let mut ids = HashSet::new();
        for page in &self.pages {
            if !id(&page.id)
                || !ids.insert(&page.id)
                || page.name.trim().is_empty()
                || page.name.len() > 72
                || page.app.len() > 180
                || page.items.len() > 100
            {
                return Err(invalid("Revisa el nombre de la página o el número de elementos."));
            }
            for t in &page.items {
                if !id(&t.id)
                    || !ids.insert(&t.id)
                    || !id(&t.icon)
                    || !color(&t.tint)
                    || !color(&t.color)
                    || t.label.len() > 180
                    || !(40..=1000).contains(&t.w)
                    || !(40..=600).contains(&t.h)
                    || !(0..=1000 - t.w).contains(&t.x)
                    || !(0..=600 - t.h).contains(&t.y)
                {
                    return Err(invalid("La posición o el tamaño del botón está fuera de rango."));
                }
                if !matches!(t.fit.as_str(), "" | "cover" | "contain" | "fill") {
                    return Err(invalid("Revisa el ajuste de la imagen multimedia."));
                }
                if !t.image.is_empty()
                    && !(t.kind == "photo" && crate::media::valid(&t.image))
                    && (!t.image.starts_with("data:image/jpeg;base64,")
                        || t.image.len() > 1_500_000)
                {
                    return Err(invalid("Vuelve a elegir la imagen."));
                }
                match (&*t.kind, &t.action) {
                    ("button", Some(a)) => a
                        .validate()
                        .map_err(|e| invalid(format!("{} · {} · {}", page.name, t.label, e)))?,
                    ("clock" | "media" | "photo" | "cpu" | "gpu" | "ram" | "tabs", None) => (),
                    _ => return Err(invalid("Botón o widget no compatible.")),
                }
            }
        }
        if serde_json::to_vec(self)?.len() > 5_000_000 {
            return Err(invalid(
                "La configuración del deck supera los 5 MB. Reduce los iconos o las fotos existentes.",
            ));
        }
        Ok(())
    }
    pub fn references(&self, name: &str) -> bool {
        self.pages
            .iter()
            .flat_map(|p| &p.items)
            .any(|t| t.kind == "photo" && t.image.strip_prefix("asset:") == Some(name))
    }
    // Never transmit private launcher arguments, typed text or foreground app rules.
    pub fn public(&self) -> Self {
        let mut d = self.clone();
        for page in &mut d.pages {
            page.app.clear();
            for t in &mut page.items {
                t.action = None;
            }
        }
        d
    }
    pub fn resolve(&self, item: &str, key: &str) -> Option<Action> {
        let t = self
            .pages
            .iter()
            .flat_map(|p| &p.items)
            .find(|t| t.id == item)?;
        match (&*t.kind, key) {
            ("button", "") => t.action.clone(),
            ("media", "play_pause" | "previous" | "next") => {
                Some(Action::Media { key: key.into() })
            }
            _ => None,
        }
    }
    pub fn automatic(&self, exe: &str) -> Option<&str> {
        if exe.is_empty() {
            return None;
        }
        self.pages
            .iter()
            .find(|p| p.app.split(',').any(|s| s.trim().eq_ignore_ascii_case(exe)))
            .map(|p| p.id.as_str())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Deck {
        Deck::starter()
    }
    #[test]
    fn starter_pages() {
        let d = demo();
        assert_eq!(
            d.pages.iter().map(|p| &*p.name).collect::<Vec<_>>(),
            ["New 1", "New 2", "New 3"]
        );
        assert!(d.pages[1..]
            .iter()
            .all(|p| p.items.is_empty() && p.app.is_empty()));
        let items = &d.pages[0].items;
        assert_eq!(items.len(), 31);
        for (i, t) in items.iter().enumerate() {
            assert!(
                items[..i].iter().all(|o| t.x >= o.x + o.w
                    || o.x >= t.x + t.w
                    || t.y >= o.y + o.h
                    || o.y >= t.y + t.h),
                "overlap at {}",
                t.label
            );
        }
        for (x, y, label) in [
            (670, 120, "Anterior"),
            (780, 120, "Reproducir / Pausar"),
            (890, 120, "Siguiente"),
            (340, 360, "YouTube"),
            (450, 360, "Ajustes"),
            (560, 360, "Captura de pantalla"),
            (340, 480, "Tienda de Steam"),
            (450, 480, "Discord Web"),
            (560, 480, "ChatGPT"),
            (670, 480, "Páginas"),
        ] {
            assert!(items
                .iter()
                .any(|t| (t.x, t.y, t.label.as_str()) == (x, y, label)));
        }
    }
    #[test]
    fn clean() {
        let deck = demo();
        deck.validate().unwrap();
        assert!(!serde_json::to_string(&deck.public())
            .unwrap()
            .contains("\"action\":"));
        assert!(deck.resolve("unknown", "").is_none());
        let media = deck.pages[0]
            .items
            .iter()
            .find(|t| t.kind == "media")
            .unwrap();
        assert!(deck.resolve(&media.id, "play_pause").is_some());
        assert!(deck.resolve(&media.id, "volume_up").is_none());
    }
    #[test]
    fn invalid_deck() {
        let mut d = demo();
        let t = d.pages[0].items[0].clone();
        d.pages[0].items.push(t);
        assert!(d.validate().is_err());
        d.pages[0].items.pop();
        d.pages[0].items[0].x = i32::MAX;
        assert!(d.validate().is_err());
        d.pages[0].items[0].x = 0;
        d.return_delay = 121;
        assert!(d.validate().is_err());
    }
    #[test]
    fn app_switch() {
        let mut d = demo();
        d.pages[1].app = "steam.exe, GAME.EXE".into();
        assert_eq!(d.automatic("game.exe"), Some(d.pages[1].id.as_str()));
        assert_eq!(d.automatic("notepad.exe"), None);
    }
}
