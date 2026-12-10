use gpui::{div, img, prelude::*, px, svg, AnyElement, Hsla};

#[derive(Clone, Copy)]
pub enum Paint {
    Base,
    Accent,
    Fixed(u32),
    Raw,
}

pub struct Layer {
    pub paint: Paint,
    pub svg: &'static str,
}

pub struct Icon {
    pub name: &'static str,
    pub layers: &'static [Layer],
}

pub fn asset(path: &str) -> Option<&'static [u8]> {
    let rest = path.strip_prefix("icon/")?;
    let (name, index) = rest.trim_end_matches(".svg").rsplit_once('-')?;
    let index: usize = index.parse().ok()?;
    let icon = super::icon_data::ALL.iter().find(|i| i.name == name)?;
    icon.layers.get(index).map(|l| l.svg.as_bytes())
}

impl Icon {
    pub fn render(&'static self, size: f32, base: Hsla, accent: Hsla) -> AnyElement {
        self.render_wh(size, size, base, accent)
    }

    pub fn render_wh(&'static self, w: f32, h: f32, base: Hsla, accent: Hsla) -> AnyElement {
        let mut el = div().relative().flex_none().w(px(w)).h(px(h));
        for (i, layer) in self.layers.iter().enumerate() {
            let path = format!("icon/{}-{}.svg", self.name, i);
            let child = match layer.paint {
                Paint::Raw => img(super::assets::svg_image_static(layer.svg)).absolute().top_0().left_0().w(px(w)).h(px(h)).into_any_element(),
                paint => {
                    let color = match paint {
                        Paint::Base => base,
                        Paint::Accent => accent,
                        Paint::Fixed(rgb) => gpui::rgb(rgb).into(),
                        Paint::Raw => base,
                    };
                    svg().path(path).absolute().top_0().left_0().w(px(w)).h(px(h)).text_color(color).into_any_element()
                }
            };
            el = el.child(child);
        }
        el.into_any_element()
    }
}
