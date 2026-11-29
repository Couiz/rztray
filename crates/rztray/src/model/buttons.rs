//! Button assignments ([`Cap::Buttons`]): the action of each physical
//! button, on the normal and the Hypershift layer.

use rzproto::catalog::{ButtonDef, Cap};
use rzproto::{Action, Button, Layer, SettingKey};

use super::Edit;

/// The layers, by index in [`ButtonsView::actions`].
pub const LAYERS: [Layer; 2] = [Layer::Normal, Layer::Hypershift];

/// The buttons as the window shows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonsView {
    /// The entry's buttons, in list order; empty without [`Cap::Buttons`].
    pub defs: &'static [ButtonDef],
    /// `[layer][button]`, buttons in `defs` order. Each is `None` until
    /// read; the Hypershift layer is empty when the entry has none.
    pub actions: [Vec<Option<Action>>; 2],
}

impl ButtonsView {
    /// Nothing read yet, for `cap`, or no buttons for other capabilities.
    pub fn new(cap: Option<&Cap>) -> ButtonsView {
        let Some(&Cap::Buttons {
            ids, hypershift, ..
        }) = cap
        else {
            return ButtonsView::default();
        };
        ButtonsView {
            defs: ids,
            actions: [
                vec![None; ids.len()],
                vec![None; ids.len() * hypershift as usize],
            ],
        }
    }

    /// The index of `button` in [`Self::defs`].
    pub fn index(&self, button: Button) -> Option<usize> {
        self.defs.iter().position(|d| d.id == button.0)
    }

    /// The buttons, in list order.
    pub fn buttons(&self) -> impl Iterator<Item = Button> + '_ {
        self.defs.iter().map(|d| Button(d.id))
    }

    /// The layers the entry has.
    pub fn layers(&self) -> &'static [Layer] {
        if self.actions[1].is_empty() {
            &LAYERS[..1]
        } else {
            &LAYERS
        }
    }

    /// The action of `button` on `layer`, when read.
    pub fn get(&self, layer: Layer, button: Button) -> Option<&Action> {
        let i = self.index(button)?;
        self.actions[layer as usize].get(i)?.as_ref()
    }

    fn slot(&mut self, layer: Layer, button: Button) -> Option<&mut Option<Action>> {
        let i = self.index(button)?;
        self.actions[layer as usize].get_mut(i)
    }

    /// Stores what a read found (`None`: the read failed, hide it).
    /// Buttons and layers the entry lacks are ignored.
    pub fn set_read(&mut self, layer: Layer, button: Button, action: Option<Action>) {
        if let Some(s) = self.slot(layer, button) {
            *s = action;
        }
    }

    /// Whether any button was read: the page has something to show.
    pub fn any_read(&self) -> bool {
        self.actions.iter().flatten().any(Option::is_some)
    }

    /// The Normal layer's actions with the left button first, and where
    /// button `index` (in [`Self::defs`]) is among them: what
    /// [`crate::editor::click_warning`] checks. An unread button counts as
    /// one that does not click.
    pub fn click_list(&self, index: usize) -> (Vec<Action>, usize) {
        let mut order: Vec<usize> = (0..self.defs.len()).collect();
        if let Some(left) = self.index(Button::LEFT) {
            order.retain(|&i| i != left);
            order.insert(0, left);
        }
        let list = order
            .iter()
            .map(|&i| {
                self.actions[0]
                    .get(i)
                    .cloned()
                    .flatten()
                    .unwrap_or(Action::Disabled)
            })
            .collect();
        let at = order.iter().position(|&i| i == index).unwrap_or(index);
        (list, at)
    }
}

/// One button assignment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonEdit {
    pub layer: Layer,
    pub button: Button,
    pub action: Action,
}

impl ButtonEdit {
    /// The same selector rzproto's write-after-read rule uses.
    pub fn key(&self) -> SettingKey {
        rzproto::cap::buttons::key(self.button, self.layer)
    }
}

impl Edit for ButtonEdit {
    type Target = ButtonsView;

    fn apply(&self, v: &mut ButtonsView) {
        if let Some(Some(a)) = v.slot(self.layer, self.button) {
            *a = self.action.clone();
        }
    }

    /// Unread (or not on this device): `self`, so there is nothing to
    /// change or undo.
    fn current(&self, v: &ButtonsView) -> ButtonEdit {
        ButtonEdit {
            action: v
                .get(self.layer, self.button)
                .unwrap_or(&self.action)
                .clone(),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::MouseButton;

    fn viper() -> ButtonsView {
        let info = rzproto::catalog::by_pid(rzproto::PID_WIRED).unwrap();
        ButtonsView::new(info.caps.iter().find(|c| matches!(c, Cap::Buttons { .. })))
    }

    fn read_all(v: &mut ButtonsView) {
        let buttons: Vec<Button> = v.buttons().collect();
        for &layer in v.layers() {
            for &b in &buttons {
                v.set_read(layer, b, Some(Action::Mouse(MouseButton::Left)));
            }
        }
    }

    #[test]
    fn click_list_puts_the_left_button_first() {
        let mut v = viper();
        read_all(&mut v);
        let right = v.index(Button::RIGHT).unwrap();
        v.set_read(Layer::Normal, Button::RIGHT, Some(Action::Disabled));
        // The Viper lists the left button first: the same order.
        assert_eq!(v.index(Button::LEFT), Some(0));
        let (list, at) = v.click_list(right);
        assert_eq!((list.len(), at), (v.defs.len(), right));
        assert_eq!(list[right], Action::Disabled);
        // Another order, and an unread button.
        v.defs = &[
            ButtonDef {
                id: 0x02,
                name: "right",
            },
            ButtonDef {
                id: 0x01,
                name: "left",
            },
        ];
        v.actions = [
            vec![None, Some(Action::Mouse(MouseButton::Left))],
            Vec::new(),
        ];
        let (list, at) = v.click_list(0);
        assert_eq!(
            list,
            [Action::Mouse(MouseButton::Left), Action::Disabled],
            "left first; unread does not click"
        );
        assert_eq!(at, 1);
    }

    #[test]
    fn buttons_come_from_the_entry() {
        let v = viper();
        let list: Vec<Button> = v.buttons().collect();
        assert_eq!(list, crate::editor::BUTTONS, "the window's button order");
        assert_eq!(v.layers(), &LAYERS);
        assert!(!v.any_read());
        assert_eq!(v.index(Button::BOTTOM), Some(7));
        assert_eq!(v.index(Button(0x77)), None);
        let flat = ButtonsView::new(Some(&Cap::Buttons {
            ids: v.defs,
            hypershift: false,
            side_plate: false,
        }));
        assert_eq!(flat.layers(), &[Layer::Normal]);
        assert!(ButtonsView::new(None).defs.is_empty());
    }

    #[test]
    fn undo_restores_the_old_action() {
        let mut v = viper();
        read_all(&mut v);
        let mut h = History::<ButtonEdit>::default();
        let c = ButtonEdit {
            layer: Layer::Hypershift,
            button: Button::LEFT,
            action: Action::Disabled,
        };
        let w = h.apply(&mut v, c.clone()).unwrap();
        assert_eq!(w.before.action, Action::Mouse(MouseButton::Left));
        assert_eq!(
            v.get(Layer::Hypershift, Button::LEFT),
            Some(&Action::Disabled)
        );
        assert_eq!(
            v.get(Layer::Normal, Button::LEFT),
            Some(&Action::Mouse(MouseButton::Left)),
            "the other layer stays"
        );
        h.undo(&mut v);
        assert_eq!(
            v.get(Layer::Hypershift, Button::LEFT),
            Some(&Action::Mouse(MouseButton::Left))
        );
        h.redo(&mut v);
        assert_eq!(
            v.get(Layer::Hypershift, Button::LEFT),
            Some(&Action::Disabled)
        );
    }

    #[test]
    fn unread_or_missing_buttons_change_nothing() {
        let mut v = viper();
        v.set_read(Layer::Normal, Button::LEFT, Some(Action::Disabled));
        let before = v.clone();
        let mut h = History::<ButtonEdit>::default();
        for (layer, button) in [
            (Layer::Normal, Button::RIGHT),
            (Layer::Hypershift, Button::LEFT),
            (Layer::Normal, Button(0x77)),
        ] {
            let c = ButtonEdit {
                layer,
                button,
                action: Action::DoubleClick,
            };
            assert_eq!(h.apply(&mut v, c), None, "{layer:?} {button:?}");
        }
        assert_eq!(v, before);
        // A read that failed hides the button again.
        v.set_read(Layer::Normal, Button::LEFT, None);
        assert!(!v.any_read());
    }

    #[test]
    fn key_is_rzprotos_selector() {
        let c = ButtonEdit {
            layer: Layer::Hypershift,
            button: Button::FORWARD,
            action: Action::Disabled,
        };
        assert_eq!(
            c.key(),
            rzproto::cap::buttons::key(Button::FORWARD, Layer::Hypershift)
        );
        assert_ne!(
            c.key(),
            ButtonEdit {
                layer: Layer::Normal,
                ..c.clone()
            }
            .key()
        );
    }
}
