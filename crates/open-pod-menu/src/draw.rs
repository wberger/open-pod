// SPDX-License-Identifier: GPL-3.0-or-later
//! What a menu frame shows: the background, each option by its type, state and light, then the
//! menu's extras. Coordinates are the 640×480 screen's.

use open_pod_formats::menu::{Align, Frame, MenuOption, OptionKind};
use open_pod_frame::{MenuFrame, Span, SpriteDraw, SpriteMirror, TextDraw, UNTINTED};
use open_pod_hud::{FontId, TextSize};

use crate::front_end::{FrontEnd, poly_variable};
use crate::menu_id::MenuId;

use crate::{focus, graph, results};
use open_pod_formats::menu::OptionState;

/// The car menu's texts: font 2, the setup values in their boxes, the car's name over the
/// image, the player's name in the Players box.
const CAR_FONT: FontId = FontId(2);
const VALUE_BOXES: [Frame; 5] = [
    Frame {
        left: 527,
        top: 225,
        right: 575,
        bottom: 243,
    },
    Frame {
        left: 528,
        top: 278,
        right: 576,
        bottom: 295,
    },
    Frame {
        left: 528,
        top: 329,
        right: 576,
        bottom: 347,
    },
    Frame {
        left: 528,
        top: 380,
        right: 576,
        bottom: 398,
    },
    Frame {
        left: 529,
        top: 431,
        right: 577,
        bottom: 449,
    },
];
/// A value stands this far below the middle of its box, plus half its height.
const VALUE_DROP: i32 = 2;
/// The car's name: centred on x 401, standing on 90 plus half its height.
const CAR_NAME_AT: (i32, i32) = (401, 90);
/// The player's name: centred on x 91, standing on 340 plus half its height.
const PLAYER_NAME_AT: (i32, i32) = (91, 340);
/// The cursor line's room.
const CURSOR_ROOM: usize = 32;
/// A label keeps this far from its frame's side.
const LABEL_MARGIN: i32 = 5;

impl FrontEnd {
    /// The frame to draw. Poly buttons keep the image they last showed, as the game stores it in
    /// the option.
    pub fn frame(&mut self) -> MenuFrame {
        if self.help == crate::help::Help::Shown {
            return crate::help::help_frame();
        }
        let menu = self.menu_id();
        let mut frame = MenuFrame {
            menu: crate::graphics::screen(menu),
            ..MenuFrame::default()
        };
        frame.sprites.push(SpriteDraw {
            id: self
                .results_background(menu)
                .unwrap_or(self.menus[self.current].background),
            x: 0,
            y: 0,
            mirror: SpriteMirror::None,
            part: None,
            size: None,
        });

        for index in 0..self.menus[self.current].options.len() {
            self.update_poly(index);
            let option = self.option(index);
            if option.state == OptionState::Hidden {
                continue;
            }
            let light = self.light(index);
            let at = |id: i32| SpriteDraw {
                id,
                x: option.frame.left,
                y: option.frame.top,
                mirror: SpriteMirror::None,
                part: None,
                size: None,
            };
            let image = self.option_image(index, light);
            // With models, the car's model stands in its image's place.
            let model =
                menu == MenuId::Cars && index == crate::handlers::cars::IMAGE && self.car_models();
            if let Some(id) = image.filter(|&id| id >= 0 && !model) {
                frame.sprites.push(at(id));
            }

            let text = match &option.kind {
                OptionKind::Text | OptionKind::SubMenu { .. } => Some(option.label.text.as_str()),
                OptionKind::EditBox(edit) | OptionKind::ImageEditBox { text: edit, .. } => {
                    Some(edit.text.as_str())
                }
                _ => None,
            };
            if let Some(text) = text
                && let Some(mut draw) = self.label(option, text)
            {
                draw.tint = self.label_tint(menu, index);
                frame.texts.push(draw);
            }
            if let OptionKind::EditBox(edit) = &option.kind
                && let Some(draw) = self.cursor(option, &edit.text, edit.cursor)
            {
                frame.texts.push(draw);
            }
        }

        if menu == MenuId::Setup {
            frame.spans = graph::spans(&self.setup());
        }
        self.draw_border(&mut frame.spans);
        self.menu_extras(menu, &mut frame);
        if self.input.pointer_seen {
            frame.cursor = Some(focus::cursor(&self.fonts, self.input.pointer));
        }
        frame
    }

    /// The image an option shows, by its kind, state and light; `None` for none.
    fn option_image(&self, index: usize, light: Light) -> Option<i32> {
        let option = self.option(index);
        let lit = light == Light::Lit;
        match &option.kind {
            OptionKind::Image { images } => button_image(*images, option.state, light),
            OptionKind::SubMenuImage { images, .. } => {
                if option.state == OptionState::Checked {
                    lit.then_some(images[1])
                } else {
                    Some(images[usize::from(lit)])
                }
            }
            OptionKind::CheckBox { checked, images } => match (checked, lit) {
                (true, true) | (false, false) => {
                    (option.state != OptionState::Checked).then_some(images[0])
                }
                (true, false) | (false, true) => Some(images[1]),
            },
            OptionKind::Poly(poly) => Some(poly.default_image),
            OptionKind::ImageEditBox { images, set, .. } => (option.state != OptionState::Checked)
                .then(|| {
                    if *set || index == self.focus {
                        images[1]
                    } else {
                        images[0]
                    }
                }),
            _ => None,
        }
    }

    /// What a menu's frame callback adds: the car menu's texts, the results' pages, the ghost
    /// page's lap digits, the track menu's title and info lines, the records screen.
    fn menu_extras(&self, menu: MenuId, frame: &mut MenuFrame) {
        if menu == MenuId::Cars {
            self.car_texts(&mut frame.texts);
        }
        let race_page = (menu == MenuId::Results)
            .then_some(self.results.as_ref())
            .flatten()
            .map(|results| {
                let track = &self.track_title();
                if self.poly[crate::handlers::RESULTS_PAGE_VARIABLE] == 0 {
                    results::ranking(&self.fonts, &self.result_texts, track, results)
                } else {
                    results::records(&self.fonts, &self.result_texts, track, results)
                }
            });
        for page in race_page.into_iter().chain(self.attack_page(menu)) {
            frame.texts.extend(page.texts);
            frame.tints.extend(page.tints);
            frame.spans.extend(page.spans);
        }
        frame.sprites.extend(self.ghost_lap_digits(menu));
        frame.sprites.extend(self.bonus_image(menu));
        frame.texts.extend(self.track_menu_title(menu));
        frame.texts.extend(self.track_info_texts(menu));
        frame.texts.extend(self.records_texts(menu));
        frame.sprites.extend(self.lobby_preview(menu));
        frame.sprites.extend(self.track_menu_preview(menu));
        frame.texts.extend(self.lobby_texts(menu));
        frame.spans.extend(self.key_spans(menu));
        frame.sprites.extend(self.session_sprites(menu));
        frame.texts.extend(self.session_texts(menu));
        self.championship_extras(menu, frame);
        let (plates, titles) = self.graphics_extras(menu);
        frame.sprites.extend(plates);
        frame.texts.extend(titles);
        let (field, title) = self.connection_extras(menu);
        frame.sprites.extend(field);
        frame.texts.extend(title);
    }

    /// The focused option's border, after the graph. The animation steps once per 60 Hz frame
    /// passed; without one it is drawn as it stands.
    fn draw_border(&mut self, spans: &mut Vec<Span>) {
        let border = focus::border(self.menu_id(), self.focus);
        let frame = self.option(self.focus).frame;
        let steps = self.animation_ms / focus::STEP_MS;
        self.animation_ms %= focus::STEP_MS;
        if steps == 0 {
            self.animation.clone().draw(border, &frame, spans);
            return;
        }
        for _ in 1..steps {
            self.animation.draw(border, &frame, &mut Vec::new());
        }
        self.animation.draw(border, &frame, spans);
    }

    /// The car menu's frame callback: the setup values in their boxes, the car's name and the
    /// choosing player's, each centred.
    fn car_texts(&self, texts: &mut Vec<TextDraw>) {
        let font = self.fonts.get(CAR_FONT);
        let centred = |text: String, x: i32, y: i32| {
            let (width, height) = font.measure(text.as_bytes(), TextSize::Full);
            TextDraw {
                font: CAR_FONT,
                size: TextSize::Full,
                x: x - width / 2,
                y: y + height / 2,
                text,
                tint: UNTINTED,
            }
        };
        let settings = self.setup();
        let values = [
            settings.accelerate,
            settings.brakes,
            settings.grip,
            settings.handling,
            settings.speed,
        ];
        for (value, frame) in values.into_iter().zip(VALUE_BOXES) {
            let x = i32::midpoint(frame.left, frame.right);
            let y = i32::midpoint(frame.top, frame.bottom) + VALUE_DROP;
            texts.push(centred(value.to_string(), x, y));
        }
        let car = self.catalog.cars[self.car].name.clone();
        texts.push(centred(car, CAR_NAME_AT.0, CAR_NAME_AT.1));
        let player = self.settings.players[self.turns.chooser.index()].clone();
        texts.push(centred(player, PLAYER_NAME_AT.0, PLAYER_NAME_AT.1));
    }

    /// An edit box's cursor: a `-` under the character, in a line of spaces as long as the text,
    /// aligned as the label and standing a quarter of its height below the frame.
    fn cursor(&self, option: &MenuOption, text: &str, cursor: i32) -> Option<TextDraw> {
        let at = usize::try_from(cursor)
            .ok()
            .filter(|&at| at < CURSOR_ROOM)?;
        let mut line: Vec<u8> = vec![b' '; text.len().max(at + 1).min(CURSOR_ROOM)];
        line[at] = b'-';
        let line = String::from_utf8(line).ok()?;
        let mut draw = self.label(option, &line)?;
        let (_, height) = self
            .fonts
            .get(draw.font)
            .measure(line.as_bytes(), draw.size);
        draw.y = option.frame.bottom + height / 4;
        Some(draw)
    }

    /// A label in its frame: centred on the frame's middle row, aligned in its width.
    fn label(&self, option: &MenuOption, text: &str) -> Option<TextDraw> {
        let size = match option.label.size {
            0 => TextSize::Full,
            1 => TextSize::Half,
            _ => return None,
        };
        let font = FontId(usize::from(option.label.font));
        let (width, height) = self.fonts.get(font).measure(text.as_bytes(), size);
        let frame = option.frame;
        let x = match option.label.align {
            Align::Left => frame.left + LABEL_MARGIN,
            Align::Centre => i32::midpoint(frame.left, frame.right) - width / 2,
            Align::Right => frame.right - LABEL_MARGIN - width,
        };
        let y = frame.top + (frame.bottom - frame.top - height) / 2 + height;
        Some(TextDraw {
            font,
            size,
            x,
            y,
            text: text.to_owned(),
            tint: UNTINTED,
        })
    }

    /// A poly button's image: its value's, or with the light the next value's when the value ends
    /// in 0.
    fn update_poly(&mut self, index: usize) {
        let OptionKind::Poly(poly) = &self.option(index).kind else {
            return;
        };
        let value = self.poly[poly_variable(poly.variable)];
        let Some(at) = poly.values.iter().position(|v| v.value == value) else {
            return;
        };
        let state = self.option(index).state;
        let lit = self.lit(index);
        let next = poly
            .values
            .get(at + 1)
            .filter(|_| value % 10 == 0)
            .map(|v| (v.value, v.image));
        let own = poly.values[at].image;
        let image = if index == self.focus {
            match state {
                OptionState::Selectable => Some(match next {
                    Some((next_value, image)) if lit && next_value == value + 1 => image,
                    _ => own,
                }),
                OptionState::Checked if !lit => Some(-1),
                OptionState::Checked => Some(next.map_or(own, |(_, image)| image)),
                _ => None,
            }
        } else {
            Some(own)
        };
        if let Some(image) = image
            && let OptionKind::Poly(poly) = &mut self.option_mut(index).kind
        {
            poly.default_image = image;
        }
    }
}

impl FrontEnd {
    /// Whether option `index` is pressed down.
    fn light(&self, index: usize) -> Light {
        if self.lit(index) {
            Light::Lit
        } else {
            Light::Unlit
        }
    }
}

/// Whether an option is pressed down under the pointer or key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Light {
    Lit,
    Unlit,
}

/// An image button's image by state and light: shown only its first; disabled first or
/// second; selectable second or third; pressed third when lit.
fn button_image(images: [i32; 3], state: OptionState, light: Light) -> Option<i32> {
    use OptionState::{Checked, Disabled, Selectable, Shown};
    let lit = light == Light::Lit;
    match (state, lit) {
        (Shown, _) | (Disabled, false) => Some(images[0]),
        (Disabled, true) | (Selectable, false) => Some(images[1]),
        (Selectable | Checked, true) => Some(images[2]),
        _ => None,
    }
}
