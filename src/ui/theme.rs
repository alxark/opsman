use gpui::{Rgba, WindowAppearance, rgb};

use crate::config::Theme;

pub(super) struct Palette {
    pub appearance: WindowAppearance,
    pub background: Rgba,
    pub panel: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub separator: Rgba,
    pub border: Rgba,
    pub row_border: Rgba,
    pub accent: Rgba,
    pub hover: Rgba,
    pub selection: Rgba,
    pub selected_text: Rgba,
    pub switch_off: Rgba,
    pub switch_on: Rgba,
    pub error: Rgba,
}

impl Palette {
    pub fn new(theme: Theme) -> Self {
        match theme {
            Theme::Light => Self {
                appearance: WindowAppearance::Light,
                background: rgb(0xffffff),
                panel: rgb(0xf6f8fb),
                text: rgb(0x1b293b),
                muted: rgb(0x64748b),
                separator: rgb(0x94a3b8),
                border: rgb(0xe1e5ec),
                row_border: rgb(0xeaeef4),
                accent: rgb(0x326ce5),
                hover: rgb(0xeceff4),
                selection: rgb(0xe1ebff),
                selected_text: rgb(0x1847a2),
                switch_off: rgb(0x748094),
                switch_on: rgb(0x16894a),
                error: rgb(0xb42318),
            },
            Theme::Dark => Self {
                appearance: WindowAppearance::Dark,
                background: rgb(0x10151d),
                panel: rgb(0x181f2a),
                text: rgb(0xe2e8f0),
                muted: rgb(0xa6b5c8),
                separator: rgb(0x7d8da5),
                border: rgb(0x344154),
                row_border: rgb(0x263141),
                accent: rgb(0x80afff),
                hover: rgb(0x253144),
                selection: rgb(0x203e6b),
                selected_text: rgb(0xd0e3ff),
                switch_off: rgb(0x7d8da5),
                switch_on: rgb(0x24a574),
                error: rgb(0xff9b91),
            },
        }
    }
}
