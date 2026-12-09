//! Swatches: a choice of colours, one round swatch each, as a radio group. Arrows move between
//! swatches and Space picks one.
//!
//! Moved from the Rune fork's rune-kit (row `0aaea2e89`), which upstream lacks: an app can
//! build it from Rune's public API, so it lives here, not in the fork.

use rune::{Color, El, Tx, el, row};

use rune_kit::Kit;

/// A swatch's diameter and the space between swatches, in points.
const SWATCH: f32 = 22.0;
const GAP: f32 = 8.0;

type Pick = Box<dyn Fn(usize) -> Box<dyn FnOnce(El) -> El>>;

/// `Swatches::new("Colour", &[(red, "Red"), (blue, "Blue")]).selected(Some(0)).build(&kit)`.
/// Each swatch is keyed `swatch{i}`, as SegmentedControl keys its segments.
pub(crate) struct Swatches {
    label: String,
    swatches: Vec<(Color, String)>,
    selected: Option<usize>,
    pick: Option<Pick>,
}

impl Swatches {
    /// `label` names the choice ("Colour"); each swatch's name is what a screen reader reads
    /// for it ("Red") and its tooltip.
    pub(crate) fn new<S: AsRef<str>>(
        label: impl Into<String>,
        swatches: &[(Color, S)],
    ) -> Swatches {
        Swatches {
            label: label.into(),
            swatches: swatches
                .iter()
                .map(|(c, n)| (*c, n.as_ref().to_owned()))
                .collect(),
            selected: None,
            pick: None,
        }
    }
    pub(crate) fn selected(mut self, i: Option<usize>) -> Self {
        self.selected = i;
        self
    }
    pub(crate) fn on_pick<S: 'static>(
        mut self,
        f: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    ) -> Self {
        self.pick = Some(Box::new(move |i| {
            let f = f.clone();
            Box::new(move |e: El| e.on_press_tx(move |s: &mut S, tx: &mut Tx| f(s, i, tx)))
        }));
        self
    }

    pub(crate) fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let n = self.swatches.len();
        let mut root = row()
            .role("radiogroup")
            .label(self.label)
            .focus_group()
            .gap(GAP);
        for (i, (color, name)) in self.swatches.into_iter().enumerate() {
            let on = self.selected == Some(i);
            let mut swatch = el()
                .key(format!("swatch{i}"))
                .role("radio")
                .label(name.clone())
                .help(name)
                .checked(on)
                .position_in_set(i + 1, n)
                .focusable(true)
                .focus_selected(on)
                .focus_ring(2.0, 2.0, c.border_focus)
                .size(SWATCH, SWATCH)
                .radius(SWATCH / 2.0)
                .fill(color)
                // A hairline keeps a swatch the colour of the page visible.
                .border(0.5, c.border_strong);
            if on {
                // A ring with a gap of the page between it and the colour.
                swatch = swatch.border(2.0, c.bg_base).box_shadow(rune::Shadow {
                    spread: 2.0,
                    color: c.text_base,
                    ..Default::default()
                });
            }
            if let Some(p) = &self.pick {
                swatch = p(i)(swatch);
            }
            root = root.child(swatch);
        }
        root
    }
}
