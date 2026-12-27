// SPDX-License-Identifier: GPL-3.0-or-later
//! The graphics options' words: the port's own, as the original has none. Without accents,
//! which the menu fonts lack.

use open_pod_data::Language;

use crate::graphics_settings::{Antialiasing, CarView, FrameRate, Style, VSync, WindowMode};

use crate::{Resolution, Split};

/// A screen's or a row's words.
pub(crate) struct Words {
    /// The screen's title.
    pub(crate) graphics: &'static str,
    /// The connection screen's title (menu 53): main menu's button's words (image 280).
    pub(crate) multi_player: &'static str,
    /// The rows: mode, resolution, antialiasing, V-Sync, FPS limit, style, split, car choice.
    pub(crate) rows: [&'static str; 8],
    /// Windowed, borderless, exclusive.
    pub(crate) windows: [&'static str; 3],
    /// On, off.
    pub(crate) switch: [&'static str; 2],
    /// No frame limit.
    pub(crate) unlimited: &'static str,
    /// Software, 3dfx, optimized.
    pub(crate) styles: [&'static str; 3],
    /// Per style, above and below the preview: how it looks, which assets it takes.
    pub(crate) style_captions: [[&'static str; 2]; 3],
    /// Horizontal, vertical.
    pub(crate) splits: [&'static str; 2],
    /// Portraits, models.
    pub(crate) cars: [&'static str; 2],
    /// A new antialiasing waits for the next start.
    pub(crate) restart: &'static str,
}

const ENGLISH: Words = Words {
    graphics: "Graphics",
    multi_player: "Multi Players",
    rows: [
        "Mode",
        "Resolution",
        "Antialiasing",
        "V-Sync",
        "FPS Limit",
        "Style",
        "Split screen",
        "Car choice",
    ],
    windows: ["Windowed", "Borderless", "Fullscreen"],
    switch: ["On", "Off"],
    unlimited: "Unlimited",
    styles: ["Software", "3dfx", "Optimized"],
    style_captions: [
        ["Pixelated, plain lens flare", "Software renderer's look"],
        ["Smooth, textured lens flare", "3dfx assets, less detail"],
        [
            "Smooth, textured lens flare",
            "Software detail, 3dfx models",
        ],
    ],
    splits: ["Horizontal", "Vertical"],
    cars: ["Portraits", "3D models"],
    restart: "Takes effect after a restart",
};

const FRENCH: Words = Words {
    graphics: "Graphismes",
    multi_player: "Multi Joueurs",
    rows: [
        "Mode",
        "Resolution",
        "Anticrenelage",
        "Synchro V",
        "Limite FPS",
        "Style",
        "Ecran partage",
        "Voitures",
    ],
    windows: ["Fenetre", "Sans bordure", "Plein ecran"],
    switch: ["Oui", "Non"],
    unlimited: "Illimite",
    styles: ["Logiciel", "3dfx", "Optimise"],
    style_captions: [
        ["Pixelise, reflet simple", "Rendu logiciel d'origine"],
        ["Lisse, reflet texture", "Ressources 3dfx, moins fines"],
        ["Lisse, reflet texture", "Details logiciel, modeles 3dfx"],
    ],
    splits: ["Horizontal", "Vertical"],
    cars: ["Portraits", "Modeles 3D"],
    restart: "Actif au prochain demarrage",
};

const GERMAN: Words = Words {
    graphics: "Grafik",
    multi_player: "Mehrspieler",
    rows: [
        "Modus",
        "Aufloesung",
        "Antialiasing",
        "V-Sync",
        "FPS-Limit",
        "Stil",
        "Geteilt",
        "Autowahl",
    ],
    windows: ["Fenster", "Rahmenlos", "Vollbild"],
    switch: ["An", "Aus"],
    unlimited: "Unbegrenzt",
    styles: ["Software", "3dfx", "Optimiert"],
    style_captions: [
        ["Pixelig, einfacher Linseneffekt", "Softwarerenderer Optik"],
        [
            "Glatt, texturierter Linseneffekt",
            "3dfx Daten, weniger Details",
        ],
        [
            "Glatt, texturierter Linseneffekt",
            "Software Details, 3dfx Modelle",
        ],
    ],
    splits: ["Horizontal", "Vertikal"],
    cars: ["Bilder", "3D Modelle"],
    restart: "Wirkt nach einem Neustart",
};

const SPANISH: Words = Words {
    graphics: "Graficos",
    multi_player: "Varios Jugadores",
    rows: [
        "Modo",
        "Resolucion",
        "Suavizado",
        "V-Sync",
        "Limite FPS",
        "Estilo",
        "Dividida",
        "Coches",
    ],
    windows: ["Ventana", "Sin bordes", "Completa"],
    switch: ["Si", "No"],
    unlimited: "Ilimitado",
    styles: ["Software", "3dfx", "Optimizado"],
    style_captions: [
        ["Pixelado, destello simple", "Aspecto del render software"],
        [
            "Suave, destello con textura",
            "Recursos 3dfx, menos detalle",
        ],
        [
            "Suave, destello con textura",
            "Detalle software, modelos 3dfx",
        ],
    ],
    splits: ["Horizontal", "Vertical"],
    cars: ["Imagenes", "Modelos 3D"],
    restart: "Activo tras reiniciar",
};

const ITALIAN: Words = Words {
    graphics: "Grafica",
    multi_player: "Piu' Giocatori",
    rows: [
        "Modalita",
        "Risoluzione",
        "Antialiasing",
        "V-Sync",
        "Limite FPS",
        "Stile",
        "Diviso",
        "Auto",
    ],
    windows: ["Finestra", "Senza bordi", "Intero"],
    switch: ["Si", "No"],
    unlimited: "Illimitato",
    styles: ["Software", "3dfx", "Ottimizzato"],
    style_captions: [
        ["Pixelato, riflesso semplice", "Aspetto del render software"],
        [
            "Morbido, riflesso con texture",
            "Risorse 3dfx, meno dettagli",
        ],
        [
            "Morbido, riflesso con texture",
            "Dettagli software, modelli 3dfx",
        ],
    ],
    splits: ["Orizzontale", "Verticale"],
    cars: ["Immagini", "Modelli 3D"],
    restart: "Attivo al prossimo avvio",
};

/// The words in `language`.
pub(crate) const fn words(language: Language) -> &'static Words {
    match language {
        Language::English => &ENGLISH,
        Language::French => &FRENCH,
        Language::German => &GERMAN,
        Language::Spanish => &SPANISH,
        Language::Italian => &ITALIAN,
    }
}

impl Words {
    pub(crate) const fn window(&self, mode: WindowMode) -> &'static str {
        self.windows[match mode {
            WindowMode::Windowed => 0,
            WindowMode::Borderless => 1,
            WindowMode::Exclusive => 2,
        }]
    }

    pub(crate) const fn vsync(&self, vsync: VSync) -> &'static str {
        self.switch[match vsync {
            VSync::On => 0,
            VSync::Off => 1,
        }]
    }

    /// Off in the language; MSAA by its name.
    pub(crate) const fn antialiasing(&self, antialiasing: Antialiasing) -> &'static str {
        match antialiasing {
            Antialiasing::Off => self.switch[1],
            Antialiasing::Msaa4 => "MSAA 4x",
        }
    }

    pub(crate) const fn style(&self, style: Style) -> &'static str {
        self.styles[style_index(style)]
    }

    /// The lines above and below the preview of `style`.
    pub(crate) const fn style_caption(&self, style: Style) -> [&'static str; 2] {
        self.style_captions[style_index(style)]
    }

    pub(crate) const fn split(&self, split: Split) -> &'static str {
        self.splits[match split {
            Split::Horizontal => 0,
            Split::Vertical => 1,
        }]
    }

    pub(crate) const fn cars(&self, cars: CarView) -> &'static str {
        self.cars[match cars {
            CarView::Portrait => 0,
            CarView::Model => 1,
        }]
    }
}

/// A style's place in [`Words::styles`] and [`Words::style_captions`].
const fn style_index(style: Style) -> usize {
    match style {
        Style::Software => 0,
        Style::Voodoo => 1,
        Style::Optimized => 2,
    }
}

/// `1280 x 800`.
pub(crate) fn resolution(Resolution { width, height }: Resolution) -> String {
    format!("{width} x {height}")
}

/// `60 Hz`, or no limit's word.
pub(crate) fn frame_rate(rate: FrameRate, words: &Words) -> String {
    match rate {
        FrameRate::Unlimited => words.unlimited.to_owned(),
        FrameRate::Hz60 | FrameRate::Hz120 | FrameRate::Hz240 => format!("{} Hz", rate.hz()),
    }
}
