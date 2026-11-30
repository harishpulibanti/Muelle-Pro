//! Drawing the corners' content in logical pixels: rounded fills, text and
//! system icon glyphs, placed on a window's visual tree.

use anyhow::Result;
use windows::{
    UI::{
        Color,
        Composition::{CompositionBrush, ContainerVisual, SpriteVisual, VisualCollection},
    },
    core::Interface,
};
use windows_numerics::{Vector2, Vector3};

use crate::gfx::{Gfx, Ink, LabelBrush};

pub struct Canvas<'a> {
    pub gfx: &'a Gfx,
    pub scale: f32,
    children: VisualCollection,
}

impl<'a> Canvas<'a> {
    /// Clears `root` and draws on it.
    pub fn new(gfx: &'a Gfx, root: &ContainerVisual, scale: f32) -> Result<Self> {
        let children = root.Children()?;
        children.RemoveAll()?;
        Ok(Self {
            gfx,
            scale,
            children,
        })
    }

    pub fn px(&self, value: f32) -> f32 {
        (value * self.scale).round()
    }

    fn at(&self, x: f32, y: f32) -> Vector3 {
        Vector3::new(self.px(x), self.px(y), 0.0)
    }

    pub fn add_container(&self, visual: &ContainerVisual) -> Result<()> {
        self.children.InsertAtTop(visual)?;
        Ok(())
    }

    /// A filled rounded rectangle.
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) -> Result<()> {
        let c = &self.gfx.compositor;
        let size = Vector2::new(self.px(w), self.px(h));
        let geometry = c.CreateRoundedRectangleGeometry()?;
        geometry.SetSize(size)?;
        let r = self.px(radius).min(size.X / 2.0).min(size.Y / 2.0);
        geometry.SetCornerRadius(Vector2::new(r, r))?;
        let shape = c.CreateSpriteShapeWithGeometry(&geometry)?;
        shape.SetFillBrush(&c.CreateColorBrushWithColor(color)?)?;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(size)?;
        visual.SetOffset(self.at(x, y))?;
        visual.Shapes()?.Append(&shape)?;
        self.children.InsertAtTop(&visual)?;
        Ok(())
    }

    /// A label drawn earlier, at `x`, `y` (its top left), with `opacity`.
    pub fn label(&self, label: &LabelBrush, x: f32, y: f32, opacity: f32) -> Result<SpriteVisual> {
        let sprite = self.gfx.compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&label.brush)?;
        sprite.SetSize(Vector2::new(label.width, label.height))?;
        sprite.SetOffset(self.at(x, y))?;
        if opacity < 1.0 {
            sprite.SetOpacity(opacity)?;
        }
        self.children.InsertAtTop(&sprite)?;
        Ok(sprite)
    }

    /// Any brush, stretched over a logical rectangle.
    pub fn brush(&self, brush: &CompositionBrush, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let sprite = self.gfx.compositor.CreateSpriteVisual()?;
        sprite.SetBrush(brush)?;
        sprite.SetSize(Vector2::new(self.px(w), self.px(h)))?;
        sprite.SetOffset(self.at(x, y))?;
        self.children.InsertAtTop(&sprite)?;
        Ok(())
    }

    pub fn measure(&self, text: &str, size: f32, bold: bool, ink: Ink) -> Result<LabelBrush> {
        self.gfx.text_brush_sized(text, self.scale, size, bold, ink)
    }

    /// Text with its top left at `x`, `y`; returns its logical width.
    #[allow(clippy::too_many_arguments)] // Position, size, weight, ink, opacity.
    pub fn text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        bold: bool,
        ink: Ink,
        opacity: f32,
    ) -> Result<f32> {
        let label = self.measure(text, size, bold, ink)?;
        self.label(&label, x, y, opacity)?;
        Ok(label.width / self.scale)
    }

    /// Text ending at `right`.
    #[allow(clippy::too_many_arguments)] // Position, size, weight, ink, opacity.
    pub fn text_right(
        &self,
        text: &str,
        right: f32,
        y: f32,
        size: f32,
        bold: bool,
        ink: Ink,
        opacity: f32,
    ) -> Result<()> {
        let label = self.measure(text, size, bold, ink)?;
        self.label(&label, right - label.width / self.scale, y, opacity)?;
        Ok(())
    }

    /// Text centered on `center_x`, `center_y`.
    #[allow(clippy::too_many_arguments)] // Position, size, weight, ink, opacity.
    pub fn text_centered(
        &self,
        text: &str,
        center_x: f32,
        center_y: f32,
        size: f32,
        bold: bool,
        ink: Ink,
        opacity: f32,
    ) -> Result<()> {
        let label = self.measure(text, size, bold, ink)?;
        self.label(
            &label,
            center_x - label.width / self.scale / 2.0,
            center_y - label.height / self.scale / 2.0,
            opacity,
        )?;
        Ok(())
    }

    /// A system icon centered on `center_x`, `center_y`; `zoom` 1.0 is the
    /// menu bar's 18 px square.
    pub fn glyph(
        &self,
        glyph: char,
        center_x: f32,
        center_y: f32,
        zoom: f32,
        ink: Ink,
        opacity: f32,
    ) -> Result<()> {
        let label = self
            .gfx
            .glyph_brush(&[(glyph, 1.0)], self.scale * zoom, ink)?;
        let side = label.width / self.scale;
        self.label(
            &label,
            center_x - side / 2.0,
            center_y - side / 2.0,
            opacity,
        )?;
        Ok(())
    }

    /// A drop shadow under a rounded rectangle.
    pub fn shadow(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Result<()> {
        let c = &self.gfx.compositor;
        let r = self.px(radius);
        let mask = c.CreateNineGridBrush()?;
        mask.SetSource(&self.gfx.rounded_mask(r)?)?;
        mask.SetInsets(r.ceil() + 1.0)?;
        let shadow = c.CreateDropShadow()?;
        shadow.SetMask(&mask.cast::<CompositionBrush>()?)?;
        shadow.SetBlurRadius(self.px(22.0))?;
        shadow.SetOffset(Vector3::new(0.0, self.px(8.0), 0.0))?;
        shadow.SetColor(Color {
            A: 110,
            R: 0,
            G: 0,
            B: 0,
        })?;
        let host = c.CreateSpriteVisual()?;
        host.SetSize(Vector2::new(self.px(w), self.px(h)))?;
        host.SetOffset(self.at(x, y))?;
        host.SetShadow(&shadow)?;
        self.children.InsertAtTop(&host)?;
        Ok(())
    }
}

pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}
